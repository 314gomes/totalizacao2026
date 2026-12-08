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
    println!("Inserting batch of {} RDV records", batch.len());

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
    db_work_tx: crossbeam::channel::Sender<rdv_module::EntidadeResultadoRDV>,
    logurna_work_tx: crossbeam::channel::Sender<Vec<column_structs::LogurnaStagingRow>>,
) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    // use buffer with fixed number of elements
    // the largest files do not surpass 25kb uncompressed
    // having a list of 100 buffers, each with 25kb should be enough

    let n_buffs = 100;
    let initial_buff_size = 25 * 1024;

    let (work_tx, rdv_work_rx) = crossbeam::channel::bounded::<(String, Vec<u8>)>(n_buffs);
    let (rdv_free_tx, free_rx) = crossbeam::channel::bounded::<(String, Vec<u8>)>(n_buffs);
    let (worker_error_tx, worker_error_rx) = crossbeam::channel::unbounded::<String>();

    for _ in 0..n_buffs {
        rdv_free_tx
            .send((String::new(), Vec::with_capacity(initial_buff_size)))
            .map_err(|_| channel_closed("Buffer queue closed during initialization"))?;
    }

    let mut workers = Vec::new();

    let monitor_work_tx = work_tx.clone();
    let monitor_db_work_tx = db_work_tx.clone();
    let monitor_free_rx = free_rx.clone();
    let worker_count = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let monitor_worker_count = std::sync::Arc::clone(&worker_count);
    let (monitor_stop_tx, monitor_stop_rx) = crossbeam::channel::bounded::<()>(1);
    let monitor_handle = std::thread::spawn(move || {
        loop {
            match monitor_stop_rx.recv_timeout(std::time::Duration::from_secs(5)) {
                Ok(()) | Err(crossbeam::channel::RecvTimeoutError::Disconnected) => break,
                Err(crossbeam::channel::RecvTimeoutError::Timeout) => {
                    let work_capacity = monitor_work_tx.capacity().unwrap_or(0);
                    let db_capacity = monitor_db_work_tx.capacity().unwrap_or(0);
                    let free_capacity = monitor_free_rx.capacity().unwrap_or(0);
                    let work_len = monitor_work_tx.len();
                    let db_len = monitor_db_work_tx.len();
                    let free_len = monitor_free_rx.len();

                    println!(
                        "Queues: work {}/{} ({}%), database {}/{} ({}%), free buffers {}/{} ({}%); workers started: {}",
                        work_len,
                        work_capacity,
                        queue_fullness(work_len, work_capacity),
                        db_len,
                        db_capacity,
                        queue_fullness(db_len, db_capacity),
                        free_len,
                        free_capacity,
                        queue_fullness(free_len, free_capacity),
                        monitor_worker_count.load(std::sync::atomic::Ordering::Relaxed)
                    );
                }
            }
        }
    });

    for zip_archive in zip_archives {
        let file: std::fs::File = std::fs::File::open(zip_archive)?;

        let reader = std::io::BufReader::new(file);

        let mut zip = zip::ZipArchive::new(reader)?;

        for worker_id in 0..4 {
            let rx = rdv_work_rx.clone();
            let ret_tx = rdv_free_tx.clone();

            let db_tx = db_work_tx.clone();
            let logurna_tx = logurna_work_tx.clone();
            let worker_error_tx = worker_error_tx.clone();

            workers.push(std::thread::Builder::new()
            .name(format!("worker-{}", worker_id))
            .spawn(move || {
                let result = (|| -> Result<(), Box<dyn std::error::Error + Send + Sync>> {

                let mut log_decompressed = Vec::with_capacity(initial_buff_size);

                while let Ok(mut buf) = rx.recv() {
                    let mut log_rows = Vec::new();

                    if buf.0.ends_with("-rdv.dat") {
                        // wait for a free buffer
                        let rdv_buf;

                        rdv_buf = ber::decode(&buf.1)?;
                        // println!("Worker {worker_id} parsed rdv: {:?}", rdv);

                        // send to db
                        db_tx
                            .send(rdv_buf)
                            .map_err(|_| channel_closed("RDV database queue closed"))?;
                    }
                    else if buf.0.ends_with("-log.jez") {
                        // this is a compressed text file.
                        let mut root_jez_file_reader = zip::read::ZipArchive::new(std::io::Cursor::new(&buf.1))
                            ?;

                        for i in 0..root_jez_file_reader.len() {
                            let mut internal_file = root_jez_file_reader.by_index(i)?;
                            let internal_filename = internal_file.name()?.into_owned();

                            if internal_filename == "logd.dat" {
                                // this is a text file, read it to buffer
                                internal_file.read_to_end(&mut log_decompressed)?;
                            }
                            else {
                                // this is its own .jez or .zip file. one more level of decompression required.
                                let mut iner_jez_zip_buf = Vec::new();
                                internal_file.read_to_end(&mut iner_jez_zip_buf)?;
                                // Process the decompressed buffer
                                let mut iner_jez_zip_reader = zip::read::ZipArchive::new(std::io::Cursor::new(&iner_jez_zip_buf))
                                    ?;
                                // If the inner file count is different from 1 we have a problem.
                                if iner_jez_zip_reader.len() != 1 {
                                    return Err(io::Error::new(
                                        io::ErrorKind::InvalidData,
                                        format!(
                                            "Unexpected inner file count while processing {} inside of {}. File count was {}, but we expected 1",
                                            internal_filename,
                                            buf.0,
                                            iner_jez_zip_reader.len()
                                        ),
                                    ).into());
                                }

                                let mut inner_file = iner_jez_zip_reader.by_index(0)?;
                                inner_file.read_to_end(&mut log_decompressed)?;
                            }

                            // decode de buffer to string using windows-1252 encoding
                            let log_string = encoding_rs::WINDOWS_1252.decode(&log_decompressed).0;

                            // parse each line of the log file
                            for (line_number, line) in log_string.lines().enumerate() {
                                let log_row = column_structs::LogurnaStagingRow::new(
                                    &buf.0,
                                    &internal_filename,
                                    (line_number + 1) as u64,
                                    line
                                );
                                log_rows.push(log_row?);
                            }

                            log_decompressed.clear();
                        }

                        // send to db
                        logurna_tx
                            .send(log_rows)
                            .map_err(|_| channel_closed("Log database queue closed"))?;
                    }

                    // transmit the cleared buffer back to the free channel
                    buf.0.clear();
                    buf.1.clear();

                    // Worker may still be alive when the main thread has finished.
                    let _ = ret_tx
                        .send(buf);

                }

                Ok(())
                })();
                if let Err(error) = &result {
                    let _ = worker_error_tx.send(error.to_string());
                }
                result
            })?);
            worker_count.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        }

        for i in 0..zip.len() {
            let mut file = zip.by_index(i)?;
            let name = file.name()?.to_string();

            if name.ends_with("-rdv.dat") | name.ends_with("-log.jez") {
                // println!("Found file: {}", name);
                // get a free buffer from the free channel
                let mut buf = crossbeam::select! {
                    recv(free_rx) -> buffer => buffer?,
                    recv(worker_error_rx) -> error => {
                        let error = error.map_err(|_| channel_closed("Worker error channel closed"))?;
                        return Err(io::Error::other(format!("RDV worker failed: {error}")).into());
                    }
                };
                // read the file into the buffer
                file.read_to_end(&mut buf.1)?;
                buf.0 = name;
                // send the buffer to the work channel
                work_tx
                    .send(buf)
                    .map_err(|_| channel_closed("RDV worker queue closed"))?;
            }
        }
    }

    drop(rdv_work_rx);
    drop(work_tx);
    drop(free_rx);
    drop(rdv_free_tx);

    monitor_stop_tx
        .send(())
        .map_err(|_| channel_closed("Queue monitor thread stopped unexpectedly"))?;
    monitor_handle
        .join()
        .map_err(|payload| thread_panic_error("Queue monitor", payload))?;

    for worker in workers {
        worker
            .join()
            .map_err(|payload| thread_panic_error("RDV worker", payload))??;
    }

    Ok(())
}

fn queue_fullness(len: usize, capacity: usize) -> usize {
    if capacity == 0 {
        0
    } else {
        len * 100 / capacity
    }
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

    // create duckdb connection
    let db_path = args.db_path;

    // quit if database file already exists
    if db_path.exists() {
        return Err(io::Error::new(
            io::ErrorKind::AlreadyExists,
            format!("Database file already exists: {}", db_path.display()),
        )
        .into());
    }

    let config = duckdb::Config::default().max_memory("200MB")?.threads(4)?;

    let conn = duckdb::Connection::open_with_flags(&db_path, config)?;

    conn.execute("SET preserve_insertion_order = false;", [])?;

    for schema_def_file in &args.schema_def_files {
        let schema_def = std::fs::read_to_string(schema_def_file)?;
        conn.execute_batch(&schema_def)?;
    }

    // constant for communication channel size
    const CHANNEL_CAP: usize = 10;

    // create communcation channel for the workers to send data to the database
    let (rdv_db_work_tx, rdv_db_work_rx) =
        crossbeam::channel::bounded::<rdv_module::EntidadeResultadoRDV>(CHANNEL_CAP);

    // create communication channel for the logurna_staging table
    let (logurna_db_work_tx, logurna_db_work_rx) =
        crossbeam::channel::bounded::<Vec<column_structs::LogurnaStagingRow>>(CHANNEL_CAP);

    // fill the free channel with empty buffers

    // create new thread to iterate over zip archives
    let zip_crawler_handle = std::thread::Builder::new()
        .name("zip-crawler".to_owned())
        .spawn(move || iterate_zip_archives(&zip_archives, rdv_db_work_tx, logurna_db_work_tx))?;

    // create new thread to receive data from workers and insert into database
    let db_inserter_handle = std::thread::Builder::new()
        .name("database-inserter".to_owned())
        .spawn(
            move || -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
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

                    let mylogs = logurna_db_work_rx.recv().map_err(|_| {
                        channel_closed("Log database queue closed before the matching RDV")
                    })?;
                    // batch_logs.push(mylogs);

                    conn.execute_batch("BEGIN TRANSACTION;")?;

                    for row in mylogs {
                        logs_adr.append_row(params![
                            row.rdv_pleito,
                            row.rdv_fase,
                            row.rdv_identificacao_municipio_zona_municipio,
                            row.rdv_identificacao_municipio_zona_zona,
                            // row.rdv_identificacao_local,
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

                        println!("Finished insertion.");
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
            },
        )?;

    zip_crawler_handle
        .join()
        .map_err(|payload| thread_panic_error("Zip crawler", payload))??;
    db_inserter_handle
        .join()
        .map_err(|payload| thread_panic_error("Database inserter", payload))??;

    println!(
        "Finished processing {} zip archives and inserting data into DuckDB database. Operation lasted {} seconds.",
        zip_archive_count,
        start.elapsed().as_secs_f64()
    );

    Ok(())
}
