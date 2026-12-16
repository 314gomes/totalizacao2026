#[cfg(not(target_env = "msvc"))]
use tikv_jemallocator::Jemalloc;
use tikv_jemalloc_ctl;

#[cfg(not(target_env = "msvc"))]
#[global_allocator]
static GLOBAL: Jemalloc = Jemalloc;

use rasn::ber;
use std::io::Read;

mod rdv;
use crate::rdv::modulo_registro_digital_voto as rdv_module;

mod column_structs;

use duckdb::{self, params};

use clap::Parser;
use crossbeam;
use std::io;
use std::path::PathBuf;

const ZIP_BUFFER_COUNT: usize = 10;
const ZIP_BUFFER_SIZE: usize = 25 * 1024;
const DATABASE_CHANNEL_CAPACITY: usize = 10;
const STAGING_SCHEMA: &str = "staging";
const FINAL_SCHEMA: &str = "main";
const DEFAULT_COMMIT_ROW_COUNT: u64 = 100_000;

type AppResult<T> = Result<T, Box<dyn std::error::Error + Send + Sync>>;
type ZipBuffer = (String, Vec<u8>);

#[derive(Parser)]
#[command(version, about)]
struct Args {
    #[arg(long, required = true)]
    db_path: PathBuf,

    #[arg(
        long,
        num_args = 1..,
        required = true
    )]
    schema_def_files: Vec<PathBuf>,

    #[arg(
        long,
        num_args = 1..,
        required = true
    )]
    zip_archives: Vec<String>,

    /// Number of parser threads to spawn for processing zip files. Defaults to the number of available CPU cores.
    #[arg(
        long,
        default_value_t = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(1)
    )]
    parser_count: usize,
    
    /// Number of database threads to spawn for processing zip files. Defaults to the number of available CPU cores.
    #[arg(
        long,
        default_value_t = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(1)
    )]
    db_threads: usize,

    #[arg(
        long,
        default_value_t = "200MB".to_string()
    )]
    duckdb_max_memory: String,

    /// Commit each database inserter's transaction after at least this many rows are inserted.
    #[arg(long, default_value_t = DEFAULT_COMMIT_ROW_COUNT)]
    commit_row_count: u64,

    #[arg(
        long
    )]
    tmp_db_path: Option<String>,

    #[arg(
        long
    )]
    max_tmp_size: Option<String>,

}

#[cfg(not(target_env = "msvc"))]
fn print_jemalloc_stats() {
    use tikv_jemalloc_ctl::{epoch, stats};

    if let (Ok(e), Ok(allocated), Ok(active), Ok(resident), Ok(retained)) = (
        epoch::mib(),
        stats::allocated::mib(),
        stats::active::mib(),
        stats::resident::mib(),
        stats::retained::mib(),
    ) {
        let _ = e.advance();
        let alloc_b = allocated.read().unwrap_or(0) as f64 / (1024.0 * 1024.0);
        let act_b = active.read().unwrap_or(0) as f64 / (1024.0 * 1024.0);
        let res_b = resident.read().unwrap_or(0) as f64 / (1024.0 * 1024.0);
        let ret_b = retained.read().unwrap_or(0) as f64 / (1024.0 * 1024.0);

        println!(
            "jemalloc: allocated={alloc_b:.1} MiB, active={act_b:.1} MiB, resident={res_b:.1} MiB, retained={ret_b:.1} MiB"
        );
    }
}

fn print_duckdb_memory(conn: &duckdb::Connection) -> duckdb::Result<()> {
    let mut statement = conn.prepare(
        "SELECT tag, memory_usage_bytes, temporary_storage_bytes \
         FROM duckdb_memory() \
         ORDER BY memory_usage_bytes DESC",
    )?;
    let rows = statement.query_map([], |row| {
        Ok((
            row.get::<_, String>(0)?,
            row.get::<_, i64>(1)?,
            row.get::<_, i64>(2)?,
        ))
    })?;

    println!("DuckDB memory tags:");
    for row in rows {
        let (tag, memory_usage_bytes, temporary_storage_bytes) = row?;
        println!(
            "\t{tag}: memory={:.1} MiB, temporary_storage={:.1} MiB",
            memory_usage_bytes as f64 / (1024.0 * 1024.0),
            temporary_storage_bytes as f64 / (1024.0 * 1024.0),
        );
    }

    Ok(())
}

fn channel_closed(message: &str) -> io::Error {
    io::Error::new(io::ErrorKind::BrokenPipe, message.to_owned())
}

fn thread_panic_error(name: &str, payload: Box<dyn std::any::Any + Send>) -> io::Error {
    let message = payload
        .downcast_ref::<String>()
        .map(String::as_str)
        .or_else(|| payload.downcast_ref::<&'static str>().copied())
        .unwrap_or("unknown panic payload");
    io::Error::other(format!("{name} thread panicked: {message}"))
}

fn iterate_zip_archives(
    zip_archives: &[PathBuf],
    work_tx: &crossbeam::channel::Sender<ZipBuffer>,
    free_rx: &crossbeam::channel::Receiver<ZipBuffer>,
    worker_error_rx: &crossbeam::channel::Receiver<String>,
    current_zip_index: std::sync::Arc<std::sync::atomic::AtomicUsize>,
    current_zip_archive_index: std::sync::Arc<std::sync::atomic::AtomicUsize>,
    current_zip_archive_len: std::sync::Arc<std::sync::atomic::AtomicUsize>,
    current_zip_looked: std::sync::Arc<std::sync::atomic::AtomicUsize>,
) -> AppResult<()> {
    for zip_archive in zip_archives {
        current_zip_index.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let file: std::fs::File = std::fs::File::open(zip_archive)?;

        let reader = std::io::BufReader::new(file);
        let mut zip =
            zip::unstable::read::ZipIterable::try_new(reader, zip::read::Config::default())?;
        current_zip_archive_len.store(zip.len(), std::sync::atomic::Ordering::Relaxed);
        let mut file_reader = std::io::BufReader::new(std::fs::File::open(zip_archive)?);

        for (i, entry) in zip.files()?.enumerate() {
            current_zip_archive_index.store(i, std::sync::atomic::Ordering::Relaxed);

            let entry = entry?;
            let name = entry.name()?.into_owned();

            if name.ends_with("-rdv.dat")
                || name.ends_with("-log.jez")
                || name.ends_with("-logsa.jez")
            {
                let mut buf = crossbeam::select! {
                    recv(free_rx) -> buffer => buffer?,
                    recv(worker_error_rx) -> error => {
                        let error = error.map_err(|_| channel_closed("Worker error channel closed"))?;
                        return Err(io::Error::other(format!("RDV worker failed: {error}")).into());
                    }
                };

                // if buf has surpassed ZIP_BUFFER_SIZE
                // try to get some RAM back
                if buf.1.capacity() > ZIP_BUFFER_SIZE {
                    buf.1.shrink_to(ZIP_BUFFER_SIZE);
                }

                let mut file =
                    entry.with_reader(&mut file_reader, zip::ZipReadOptions::default())?;
                file.read_to_end(&mut buf.1)?;
                buf.0 = name;
                work_tx
                    .send(buf)
                    .map_err(|_| channel_closed("RDV worker queue closed"))?;
            }

            current_zip_looked.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        }
    }

    Ok(())
}

fn run_worker(
    rx: crossbeam::channel::Receiver<ZipBuffer>,
    free_tx: crossbeam::channel::Sender<ZipBuffer>,
    db_tx: crossbeam::channel::Sender<column_structs::WorkerDataToDB>,
    worker_error_tx: crossbeam::channel::Sender<String>,
) -> AppResult<()> {
    let result: AppResult<()> = (|| {
        while let Ok(mut buf) = rx.recv() {

            if buf.0.ends_with("-rdv.dat") {
                let rdv: rdv_module::EntidadeResultadoRDV =
                    ber::decode(&buf.1).map_err(|error| {
                        io::Error::new(
                            io::ErrorKind::InvalidData,
                            format!("Failed to decode RDV entry {:?}: {error}", buf.0),
                        )
                    })?;
                db_tx
                    .send(column_structs::WorkerDataToDB::RDV(rdv))
                    .map_err(|_| channel_closed("RDV database queue closed"))?;
            } else if buf.0.ends_with("-log.jez") || buf.0.ends_with("-logsa.jez") {
                let mut root_jez_file_reader =
                    zip::read::ZipArchive::new(std::io::Cursor::new(&buf.1))?;

                for i in 0..root_jez_file_reader.len() {
                    let mut internal_file = root_jez_file_reader.by_index(i)?;
                    let internal_filename = internal_file.name()?.into_owned();
                    
                    let mut log_rows = Vec::new();
                    let mut log_decompressed = Vec::with_capacity(internal_file.size() as usize);

                    if internal_filename == "logd.dat" {
                        internal_file.read_to_end(&mut log_decompressed)?;
                    } else {
                        let mut inner_zip_buffer = Vec::new();
                        internal_file.read_to_end(&mut inner_zip_buffer)?;
                        let mut inner_zip =
                            zip::read::ZipArchive::new(std::io::Cursor::new(&inner_zip_buffer))?;

                        if inner_zip.len() != 1 {
                            return Err(io::Error::new(
                                io::ErrorKind::InvalidData,
                                format!(
                                    "Unexpected inner file count while processing {} inside of {}. File count was {}, but we expected 1",
                                    internal_filename,
                                    buf.0,
                                    inner_zip.len()
                                ),
                            )
                            .into());
                        }

                        inner_zip.by_index(0)?.read_to_end(&mut log_decompressed)?;
                    }

                    let log_string = encoding_rs::WINDOWS_1252.decode(&log_decompressed).0;
                    for (line_number, line) in log_string.lines().enumerate() {
                        log_rows.push(column_structs::LogurnaStagingRow::new(
                            &buf.0,
                            &internal_filename,
                            (line_number + 1) as u64,
                            line,
                        )?);
                    }
                    log_decompressed.clear();
                    
                    db_tx
                        .send(column_structs::WorkerDataToDB::Log(log_rows))
                        .map_err(|_| channel_closed("Log database queue closed"))?;
                }

            }

            buf.0.clear();
            buf.1.clear();
            let _ = free_tx.send(buf);
        }

        Ok(())
    })();

    if let Err(error) = &result {
        let _ = worker_error_tx.send(error.to_string());
    }

    result
}

fn run_database_inserter(
    mut conn: duckdb::Connection,
    rdv_db_work_rx: crossbeam::channel::Receiver<column_structs::WorkerDataToDB>,
    commit_row_count: u64,
    checkpoint_lock: std::sync::Arc<std::sync::Mutex<()>>,
) -> AppResult<()> {

    // make sure to select the staging schema
    conn.execute_batch(& format!("USE {STAGING_SCHEMA};"))?;

    let mut transaction = conn.transaction()?;

    let mut entidade_resultado_rdv_stmt =
        transaction.prepare(column_structs::ENTIDADE_RESULTADO_RDV_TEMPLATE)?;
    let mut historico_codigos_carga_adr = transaction.appender_to_db("historicoCodigosCarga", STAGING_SCHEMA)?;
    let mut eleicoes_adr = transaction.appender_to_db("eleicoes", STAGING_SCHEMA)?;
    let mut votos_cargos_adr = transaction.appender_to_db("votosCargos", STAGING_SCHEMA)?;
    let mut votos_adr = transaction.appender_to_db("votos", STAGING_SCHEMA)?;
    let mut logs_adr = transaction.appender_to_db("logurna_staging", STAGING_SCHEMA)?;
    let mut rows_since_commit = 0_u64;

    macro_rules! commit_and_restart {
        () => {{
            historico_codigos_carga_adr.flush()?;
            eleicoes_adr.flush()?;
            votos_cargos_adr.flush()?;
            votos_adr.flush()?;
            logs_adr.flush()?;

            drop(historico_codigos_carga_adr);
            drop(eleicoes_adr);
            drop(votos_cargos_adr);
            drop(votos_adr);
            drop(logs_adr);
            drop(entidade_resultado_rdv_stmt);

            let commit_guard = checkpoint_lock
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            transaction.commit()?;
            drop(commit_guard);

            transaction = conn.transaction()?;
            entidade_resultado_rdv_stmt =
                transaction.prepare(column_structs::ENTIDADE_RESULTADO_RDV_TEMPLATE)?;
            historico_codigos_carga_adr =
                transaction.appender_to_db("historicoCodigosCarga", STAGING_SCHEMA)?;
            eleicoes_adr = transaction.appender_to_db("eleicoes", STAGING_SCHEMA)?;
            votos_cargos_adr = transaction.appender_to_db("votosCargos", STAGING_SCHEMA)?;
            votos_adr = transaction.appender_to_db("votos", STAGING_SCHEMA)?;
            logs_adr = transaction.appender_to_db("logurna_staging", STAGING_SCHEMA)?;
            rows_since_commit = 0;
        }};
    }

    while let Ok(received_worker_data) = rdv_db_work_rx.recv() {

        match received_worker_data {
            column_structs::WorkerDataToDB::RDV(rdv) => {
                rows_since_commit += column_structs::insert_rdv_on(
                    rdv,
                    &mut entidade_resultado_rdv_stmt,
                    &mut historico_codigos_carga_adr,
                    &mut eleicoes_adr,
                    &mut votos_cargos_adr,
                    &mut votos_adr,
                )?;
                if rows_since_commit >= commit_row_count {
                    commit_and_restart!();
                }
            }
            column_structs::WorkerDataToDB::Log(log_rows) => {
                for row in log_rows {
                    logs_adr.append_row(params![
                        row.rdv_pleito,
                        row.rdv_fase,
                        row.rdv_identificacao_municipio_zona_municipio,
                        row.rdv_identificacao_municipio_zona_zona,
                        row.rdv_identificacao_secao,
                        row.log_internal_filename,
                        row.log_line_number,
                        row.log_timestamp,
                        row.log_level,
                        row.log_ballot_internal_number,
                        row.log_subsystem,
                        row.log_message,
                        row.log_checksum,
                    ])?;
                    rows_since_commit += 1;
                    if rows_since_commit >= commit_row_count {
                        commit_and_restart!();
                    }
                }
            }
        }
    }

    // flush and finalize the appenders
    historico_codigos_carga_adr.flush()?;
    eleicoes_adr.flush()?;
    votos_cargos_adr.flush()?;
    votos_adr.flush()?;
    logs_adr.flush()?;
    drop(historico_codigos_carga_adr);
    drop(eleicoes_adr);
    drop(votos_cargos_adr);
    drop(votos_adr);
    drop(logs_adr);
    drop(entidade_resultado_rdv_stmt);
    
    transaction.commit()?;

    Ok(())
}

fn expand_zip_patterns(
    patterns: &[String],
) -> Result<Vec<PathBuf>, Box<dyn std::error::Error + Send + Sync>> {
    let mut zip_archives = Vec::new();

    for pattern in patterns {
        let mut matched = false;
        for path in glob::glob(pattern)? {
            zip_archives.push(path?);
            matched = true;
        }

        if !matched {
            return Err(format!("Zip archive pattern matched no files: {pattern}").into());
        }
    }

    Ok(zip_archives)
}

fn main() -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    let start = std::time::Instant::now();
    let args = Args::parse();
    if args.commit_row_count == 0 {
        return Err("--commit-row-count must be greater than zero".into());
    }
    let zip_archives = expand_zip_patterns(&args.zip_archives)?;
    let zip_archive_count = zip_archives.len();

    let current_zip_index = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let current_zip_archive_index = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let current_zip_archive_len = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let current_zip_looked = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
    
    let mut total_zip_to_look: usize = 0; 
    
    if args.db_path.exists() {
        return Err(io::Error::new(
            io::ErrorKind::AlreadyExists,
            format!("Database file already exists: {}", args.db_path.display()),
        )
        .into());
    }

    // count total number of files in all zip archives for progress reporting
    for zip_archive in &zip_archives {
        let file: std::fs::File = std::fs::File::open(zip_archive)?;
        let reader = std::io::BufReader::new(file);
        let zip =
            zip::unstable::read::ZipIterable::try_new(reader, zip::read::Config::default())?;
        total_zip_to_look += zip.len();
    }

    let config = duckdb::Config::default()
    .max_memory(&args.duckdb_max_memory)?
    .threads(args.db_threads as i64)?
    .with("async_threads", "1")?
    .with("allocator_flush_threshold", "16MiB")?
    .with("allocator_bulk_deallocation_flush_threshold", "64MiB")?;

    let mut conn = duckdb::Connection::open_with_flags(&args.db_path, config)?;

    if let Some(tmp_db_path) = &args.tmp_db_path {
        conn.execute_batch(& format!("SET temp_directory = '{}';", tmp_db_path))?;
    }

    // print temp_directory
    let temp_directory: String = conn.query_row(
        "SELECT current_setting('temp_directory')",
        [],
        |row| row.get(0),
    )?;
    println!("DuckDB temp_directory: {}", temp_directory);

    if let Some(max_tmp_size) = &args.max_tmp_size {
        conn.execute_batch(& format!("SET max_temp_directory_size = '{}';", max_tmp_size))?;
    }

    // print max temp directory size
    let temp_directory: String = conn.query_row(
        "SELECT current_setting('max_temp_directory_size')",
        [],
        |row| row.get(0),
    )?;
    println!("DuckDB temp_directory: {}", temp_directory);

    conn.execute_batch("CALL disable_logging();")?;

    conn.execute("SET preserve_insertion_order = false;", [])?;
    
    conn.execute_batch(& format!("CREATE SCHEMA IF NOT EXISTS {STAGING_SCHEMA}; USE {STAGING_SCHEMA};"))?;

    let transaction = conn.transaction()?;
    for schema_def_file in &args.schema_def_files {
        let schema_input = std::fs::read_to_string(schema_def_file)?;
        
        // strip '-- STAGING-SCHEMA-IGNORE-BEGIN' and '-- STAGING-SCHEMA-IGNORE-END' blocks from the schema definition

        let mut schema_def_parsed = String::with_capacity(schema_input.len());
        let mut cursor = 0;

        while let Some(rel_start) = schema_input[cursor..].find("-- STAGING-SCHEMA-IGNORE-BEGIN") {
            let rel_end = schema_input[cursor + rel_start..]
                .find("-- STAGING-SCHEMA-IGNORE-END")
                .ok_or_else(|| {
                    io::Error::new(
                        io::ErrorKind::InvalidData,
                        format!(
                            "Found '-- STAGING-SCHEMA-IGNORE-BEGIN' without matching '-- STAGING-SCHEMA-IGNORE-END' in schema file: {}",
                            schema_def_file.display()
                        ),
                    )
                })?;

            let abs_start = cursor + rel_start;
            let abs_end = cursor + rel_start + rel_end + "-- STAGING-SCHEMA-IGNORE-END".len();

            schema_def_parsed.push_str(&schema_input[cursor..abs_start]);
            cursor = abs_end;

        }
        schema_def_parsed.push_str(&schema_input[cursor..]);

        transaction.execute_batch(&schema_def_parsed)?;
    }

    transaction.commit()?;

    let (work_tx, work_rx) = crossbeam::channel::bounded::<ZipBuffer>(ZIP_BUFFER_COUNT);
    let (free_tx, free_rx) = crossbeam::channel::bounded::<ZipBuffer>(ZIP_BUFFER_COUNT);
    let (worker_error_tx, worker_error_rx) = crossbeam::channel::unbounded::<String>();
    let (rdv_db_work_tx, rdv_db_work_rx) =
        crossbeam::channel::bounded::<column_structs::WorkerDataToDB>(DATABASE_CHANNEL_CAPACITY);

    for _ in 0..ZIP_BUFFER_COUNT {
        free_tx
            .send((String::new(), Vec::with_capacity(ZIP_BUFFER_SIZE)))
            .map_err(|_| channel_closed("Buffer queue closed during initialization"))?;
    }

    let worker_count = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));

    let mut worker_handles = Vec::with_capacity(args.parser_count);
    for worker_id in 0..args.parser_count {
        let worker_rx = work_rx.clone();
        let worker_free_tx = free_tx.clone();
        let worker_db_tx = rdv_db_work_tx.clone();
        let worker_error_tx = worker_error_tx.clone();
        let worker_handle = std::thread::Builder::new()
            .name(format!("file-worker-{worker_id}"))
            .spawn(move || {
                run_worker(
                    worker_rx,
                    worker_free_tx,
                    worker_db_tx,
                    worker_error_tx,
                )
            })?;
        worker_handles.push(worker_handle);
        worker_count.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    }

    drop(free_tx);
    drop(rdv_db_work_tx);
    drop(worker_error_tx);

    let mut db_inserters_handle = Vec::new();
    let checkpoint_lock = std::sync::Arc::new(std::sync::Mutex::new(()));

    // let db_inserter_handle = std::thread::Builder::new()
    //     .name("database-inserter".to_owned())
    //     .spawn(move || run_database_inserter(conn, rdv_db_work_rx, current_db_processed_cloned))?;
    for i in 0..args.db_threads {
        let worker_rx = rdv_db_work_rx.clone();
        let worker_conn = conn.try_clone()?; // One connection per thread
        let commit_row_count = args.commit_row_count;
        let checkpoint_lock_cloned = checkpoint_lock.clone();

        let db_inserter_handle = std::thread::Builder::new()
            .name(format!("database-inserter-{i}"))
            .spawn(move || {
                run_database_inserter(
                    worker_conn,
                    worker_rx,
                    commit_row_count,
                    checkpoint_lock_cloned,
                )
            })?;
        db_inserters_handle.push(db_inserter_handle);
    }


    let current_zip_index_cloned = current_zip_index.clone();
    let current_zip_archive_index_cloned= current_zip_archive_index.clone();
    let current_zip_archive_len_cloned= current_zip_archive_len.clone();
    let current_zip_looked_cloned= current_zip_looked.clone();
    let zip_crawler_handle = std::thread::Builder::new()
        .name("zip-crawler".to_owned())
        .spawn(move || iterate_zip_archives(
            &zip_archives,
            &work_tx,
            &free_rx,
            &worker_error_rx,
            current_zip_index_cloned,
            current_zip_archive_index_cloned,
            current_zip_archive_len_cloned,
            current_zip_looked_cloned
        ))?;

    // progress report while any of the database threads are running
    while db_inserters_handle.iter().any(|handle| !handle.is_finished()) {
        std::thread::sleep(std::time::Duration::from_secs(60));

        let current_zip_index = current_zip_index.load(std::sync::atomic::Ordering::Relaxed);
        let current_zip_archive_index = current_zip_archive_index.load(std::sync::atomic::Ordering::Relaxed);
        let current_zip_archive_len = current_zip_archive_len.load(std::sync::atomic::Ordering::Relaxed);
        let current_zip_looked = current_zip_looked.load(std::sync::atomic::Ordering::Relaxed);

        print!("\n\n\n\n");
        println!("--- Progress Report {} ---", chrono::Local::now().format("%Y-%m-%d %H:%M:%S"));
        println!(
            "Processing zip file: {}/{}",
            current_zip_index,
            zip_archive_count
        );
        println!(
            "Zip reader has processed {}/{} files in the current archive\n\t({}/{} total files processed across all archives)",
            current_zip_archive_index,
            current_zip_archive_len,
            current_zip_looked,
            total_zip_to_look
        );

        let progress =  current_zip_looked as f64 / total_zip_to_look as f64;
        println!(
            "This puts the total progress at roughly {:.2}%.",
            // estimate assuming uniform distribution of files across zip archives
            progress * 100.0
        );

        println!("Queues:");
        println!("\tzip -> worker {}", work_rx.len());
        println!("\tworker -> db {}", rdv_db_work_rx.len());
        
        // estimate ETA
        let elapsed = start.elapsed().as_secs_f64();
        let remaining = if progress > 0.0 {
            elapsed / progress * (1.0 - progress)
        } else {
            0.0
        };
        let remaining = chrono::Duration::seconds(remaining as i64);
        let eta = chrono::Local::now() + remaining;
        println!(
            "ETA: {}.",
            eta.format("%Y-%m-%d %H:%M:%S")
        );

        print_duckdb_memory(&conn)?;
        
        #[cfg(not(target_env = "msvc"))]
        print_jemalloc_stats();
        
    }
    
    // let db_inserter_result = match db_inserter_handle.join() {
    //     Ok(result) => result,
    //     Err(payload) => Err(Box::new(thread_panic_error("Database inserter", payload)) as _),
    // };
    let db_inserter_results: Vec<_> = db_inserters_handle
        .into_iter()
        .map(|db_inserter| match db_inserter.join() {
            Ok(result) => result,
            Err(payload) => Err(Box::new(thread_panic_error("Database inserter", payload)) as _),
        })
        .collect();

    for db_inserter_result in db_inserter_results {
        db_inserter_result?;
    }

    let zip_crawler_result = match zip_crawler_handle.join() {
        Ok(result) => result,
        Err(payload) => Err(Box::new(thread_panic_error("Zip crawler", payload)) as _),
    };

    let worker_results: Vec<_> = worker_handles
        .into_iter()
        .map(|worker| match worker.join() {
            Ok(result) => result,
            Err(payload) => Err(Box::new(thread_panic_error("RDV worker", payload)) as _),
        })
        .collect();


    // let conn = db_inserter_result?;
    for worker_result in worker_results {
        worker_result?;
    }
    zip_crawler_result?;

    println!(
        "Finished processing {} zip archives and inserting data into DuckDB database. Operation took {} seconds.",
        zip_archive_count,
        start.elapsed().as_secs_f64()
    );

    println!("Finalizing database schema... This may take a while.");
    
    // get list of every table in the staging schema
    let table_names = [
        "entidadeResultadoRDV",
        "historicoCodigosCarga",
        "eleicoes",
        "votosCargos",
        "votos",
        "logurna_staging"
    ];
    // move everything from staging schema to main schema
    let transaction = conn.transaction()?;

    transaction.execute_batch(& format!("CREATE SCHEMA IF NOT EXISTS {FINAL_SCHEMA}; USE {FINAL_SCHEMA};"))?;
    // create tables in the main schema based on the sql files
    for schema_def_file in &args.schema_def_files {
        let schema_input = std::fs::read_to_string(schema_def_file)?;
        transaction.execute_batch(&schema_input)?;
    }

    for t in table_names {
        // move each table from staging schema to main schema
        transaction.execute_batch(& format!("INSERT INTO {FINAL_SCHEMA}.{t} SELECT * FROM {STAGING_SCHEMA}.{t};"))?;
    }

    // remove staging schema
    transaction.execute_batch(& format!("DROP SCHEMA {STAGING_SCHEMA} CASCADE;"))?;

    transaction.commit()?;
    
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::io::{Cursor, Read, Write};

    #[test]
    fn zip_iterable_reads_selected_entries_without_indexing_all_entries() {
        let mut writer = zip::ZipWriter::new(Cursor::new(Vec::new()));
        for (name, contents) in [
            ("ignored-before.dat", b"before".as_slice()),
            ("wanted-rdv.dat", b"target contents".as_slice()),
            ("ignored-after.dat", b"after".as_slice()),
        ] {
            writer
                .start_file(name, zip::write::SimpleFileOptions::default())
                .unwrap();
            writer.write_all(contents).unwrap();
        }
        let archive_bytes = writer.finish().unwrap().into_inner();

        let mut archive = zip::unstable::read::ZipIterable::try_new(
            Cursor::new(archive_bytes.clone()),
            zip::read::Config::default(),
        )
        .unwrap();
        assert_eq!(archive.len(), 3);

        let mut content_reader = Cursor::new(archive_bytes);
        let mut found = Vec::new();
        for entry in archive.files().unwrap() {
            let entry = entry.unwrap();
            if entry.name().unwrap() == "wanted-rdv.dat" {
                let mut file = entry
                    .with_reader(&mut content_reader, zip::ZipReadOptions::default())
                    .unwrap();
                file.read_to_end(&mut found).unwrap();
            }
        }

        assert_eq!(found, b"target contents");
    }
}