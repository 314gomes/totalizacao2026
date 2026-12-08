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

const RDV_BUFFER_SIZE: usize = 128;
const WORKER_COUNT: usize = 4;
const ZIP_BUFFER_COUNT: usize = 100;
const ZIP_BUFFER_SIZE: usize = 25 * 1024;
const DATABASE_CHANNEL_CAPACITY: usize = 10;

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
}

fn insert_batch(
    conn: &duckdb::Connection,
    batch: &[rdv_module::EntidadeResultadoRDV],
    rdv_stmt: &mut duckdb::Statement<'_>,
    historico_adr: &mut duckdb::Appender<'_>,
    eleicoes_adr: &mut duckdb::Appender<'_>,
    votos_cargos_adr: &mut duckdb::Appender<'_>,
    votos_adr: &mut duckdb::Appender<'_>,
) -> duckdb::Result<()> {

    conn.execute_batch("BEGIN TRANSACTION;")?;

    if let Err(error) = column_structs::insert_batch(
        batch,
        rdv_stmt,
        historico_adr,
        eleicoes_adr,
        votos_cargos_adr,
        votos_adr,
    ) {
        conn.execute_batch("ROLLBACK;")?;
        return Err(error);
    }

    conn.execute_batch("COMMIT;")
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
) -> AppResult<()> {
    for zip_archive in zip_archives {
        let file: std::fs::File = std::fs::File::open(zip_archive)?;

        let reader = std::io::BufReader::new(file);

        let mut zip = zip::ZipArchive::new(reader)?;

        for i in 0..zip.len() {
            let mut file = zip.by_index(i)?;
            let name = file.name()?.to_string();

            if name.ends_with("-rdv.dat") || name.ends_with("-log.jez") {
                let mut buf = crossbeam::select! {
                    recv(free_rx) -> buffer => buffer?,
                    recv(worker_error_rx) -> error => {
                        let error = error.map_err(|_| channel_closed("Worker error channel closed"))?;
                        return Err(io::Error::other(format!("RDV worker failed: {error}")).into());
                    }
                };
                file.read_to_end(&mut buf.1)?;
                buf.0 = name;
                work_tx
                    .send(buf)
                    .map_err(|_| channel_closed("RDV worker queue closed"))?;
            }
        }
    }

    Ok(())
}

fn run_worker(
    rx: crossbeam::channel::Receiver<ZipBuffer>,
    free_tx: crossbeam::channel::Sender<ZipBuffer>,
    db_tx: crossbeam::channel::Sender<rdv_module::EntidadeResultadoRDV>,
    logurna_tx: crossbeam::channel::Sender<Vec<column_structs::LogurnaStagingRow>>,
    worker_error_tx: crossbeam::channel::Sender<String>,
) -> AppResult<()> {
    let result: AppResult<()> = (|| {
        let mut log_decompressed = Vec::with_capacity(ZIP_BUFFER_SIZE);

        while let Ok(mut buf) = rx.recv() {
            let mut log_rows = Vec::new();

            if buf.0.ends_with("-rdv.dat") {
                let rdv = ber::decode(&buf.1)?;
                db_tx
                    .send(rdv)
                    .map_err(|_| channel_closed("RDV database queue closed"))?;
            } else if buf.0.ends_with("-log.jez") {
                let mut root_jez_file_reader =
                    zip::read::ZipArchive::new(std::io::Cursor::new(&buf.1))?;

                for i in 0..root_jez_file_reader.len() {
                    let mut internal_file = root_jez_file_reader.by_index(i)?;
                    let internal_filename = internal_file.name()?.into_owned();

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
                }

                logurna_tx
                    .send(log_rows)
                    .map_err(|_| channel_closed("Log database queue closed"))?;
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
    conn: duckdb::Connection,
    rdv_db_work_rx: crossbeam::channel::Receiver<rdv_module::EntidadeResultadoRDV>,
    logurna_db_work_rx: crossbeam::channel::Receiver<Vec<column_structs::LogurnaStagingRow>>,
) -> AppResult<()> {
    let mut entidade_resultado_rdv_stmt =
        conn.prepare(column_structs::ENTIDADE_RESULTADO_RDV_TEMPLATE)?;
    let mut historico_codigos_carga_adr = conn.appender("historicoCodigosCarga")?;
    let mut eleicoes_adr = conn.appender("eleicoes")?;
    let mut votos_cargos_adr = conn.appender("votosCargos")?;
    let mut votos_adr = conn.appender("votos")?;
    let mut logs_adr = conn.appender("logurna_staging")?;
    let mut batch = Vec::with_capacity(RDV_BUFFER_SIZE);

    while let Ok(rdv) = rdv_db_work_rx.recv() {
        batch.push(rdv);

        let log_rows = logurna_db_work_rx
            .recv()
            .map_err(|_| channel_closed("Log database queue closed before the matching RDV"))?;

        conn.execute_batch("BEGIN TRANSACTION;")?;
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
        }
        logs_adr.flush()?;
        conn.execute_batch("COMMIT")?;

        if batch.len() == RDV_BUFFER_SIZE {
            insert_batch(
                &conn,
                &batch,
                &mut entidade_resultado_rdv_stmt,
                &mut historico_codigos_carga_adr,
                &mut eleicoes_adr,
                &mut votos_cargos_adr,
                &mut votos_adr,
            )?;
            batch.clear();
        }
    }

    if !batch.is_empty() {
        insert_batch(
            &conn,
            &batch,
            &mut entidade_resultado_rdv_stmt,
            &mut historico_codigos_carga_adr,
            &mut eleicoes_adr,
            &mut votos_cargos_adr,
            &mut votos_adr,
        )?;
    }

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
    let zip_archives = expand_zip_patterns(&args.zip_archives)?;
    let zip_archive_count = zip_archives.len();

    if args.db_path.exists() {
        return Err(io::Error::new(
            io::ErrorKind::AlreadyExists,
            format!("Database file already exists: {}", args.db_path.display()),
        )
        .into());
    }

    let config = duckdb::Config::default().max_memory("200MB")?.threads(4)?;
    let conn = duckdb::Connection::open_with_flags(&args.db_path, config)?;
    conn.execute("SET preserve_insertion_order = false;", [])?;

    for schema_def_file in &args.schema_def_files {
        let schema_def = std::fs::read_to_string(schema_def_file)?;
        conn.execute_batch(&schema_def)?;
    }

    let (work_tx, work_rx) = crossbeam::channel::bounded::<ZipBuffer>(ZIP_BUFFER_COUNT);
    let (free_tx, free_rx) = crossbeam::channel::bounded::<ZipBuffer>(ZIP_BUFFER_COUNT);
    let (worker_error_tx, worker_error_rx) = crossbeam::channel::unbounded::<String>();
    let (rdv_db_work_tx, rdv_db_work_rx) =
        crossbeam::channel::bounded::<rdv_module::EntidadeResultadoRDV>(DATABASE_CHANNEL_CAPACITY);
    let (logurna_db_work_tx, logurna_db_work_rx) = crossbeam::channel::bounded::<
        Vec<column_structs::LogurnaStagingRow>,
    >(DATABASE_CHANNEL_CAPACITY);

    for _ in 0..ZIP_BUFFER_COUNT {
        free_tx
            .send((String::new(), Vec::with_capacity(ZIP_BUFFER_SIZE)))
            .map_err(|_| channel_closed("Buffer queue closed during initialization"))?;
    }

    let worker_count = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));

    let mut worker_handles = Vec::with_capacity(WORKER_COUNT);
    for worker_id in 0..WORKER_COUNT {
        let worker_rx = work_rx.clone();
        let worker_free_tx = free_tx.clone();
        let worker_db_tx = rdv_db_work_tx.clone();
        let worker_logurna_tx = logurna_db_work_tx.clone();
        let worker_error_tx = worker_error_tx.clone();
        let worker_handle = std::thread::Builder::new()
            .name(format!("rdv-worker-{worker_id}"))
            .spawn(move || {
                run_worker(
                    worker_rx,
                    worker_free_tx,
                    worker_db_tx,
                    worker_logurna_tx,
                    worker_error_tx,
                )
            })?;
        worker_handles.push(worker_handle);
        worker_count.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    }

    drop(work_rx);
    drop(free_tx);
    drop(rdv_db_work_tx);
    drop(logurna_db_work_tx);
    drop(worker_error_tx);

    let db_inserter_handle = std::thread::Builder::new()
        .name("database-inserter".to_owned())
        .spawn(move || run_database_inserter(conn, rdv_db_work_rx, logurna_db_work_rx))?;

    let zip_crawler_handle = std::thread::Builder::new()
        .name("zip-crawler".to_owned())
        .spawn(move || iterate_zip_archives(&zip_archives, &work_tx, &free_rx, &worker_error_rx))?;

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
    let db_inserter_result = match db_inserter_handle.join() {
        Ok(result) => result,
        Err(payload) => Err(Box::new(thread_panic_error("Database inserter", payload)) as _),
    };

    zip_crawler_result?;
    for worker_result in worker_results {
        worker_result?;
    }
    db_inserter_result?;

    println!(
        "Finished processing {} zip archives and inserting data into DuckDB database. Operation took {} seconds.",
        zip_archive_count,
        start.elapsed().as_secs_f64()
    );

    Ok(())
}
