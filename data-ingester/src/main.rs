use rasn::ber;
use std::io::Read;

mod rdv;
use crate::rdv::modulo_registro_digital_voto as rdv_module;

mod column_structs;

use duckdb::{self};

use clap::Parser;
use crossbeam;
use std::path::PathBuf;

const RDV_BUFFER_SIZE: usize = 2048;

#[derive(Parser)]
#[command(version, about)]
struct Args {
    #[arg(long, default_value = "../duckdb/database.db")]
    db_path: PathBuf,

    #[arg(
        long,
        num_args = 1..,
        default_values = ["../duckdb/rdv.sql", "../duckdb/logurna.sql"]
    )]
    schema_def_files: Vec<PathBuf>,

    #[arg(
        long,
        num_args = 1..,
        default_value = "../bu_imgbu_logjez_rdv_vscmr_2026_1t_AC.zip"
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

fn iterate_zip_archives(
    zip_archives: &[PathBuf],
    db_work_tx: crossbeam::channel::Sender<rdv_module::EntidadeResultadoRDV>,
) -> Result<(), Box<dyn std::error::Error>> {
    // use buffer with fixed number of elements
    // the largest files do not surpass 25kb uncompressed
    // having a list of 100 buffers, each with 25kb should be enough

    let n_buffs = 100;
    let initial_buff_size = 25 * 1024;

    let (work_tx, work_rx) = crossbeam::channel::bounded::<(String, Vec<u8>)>(n_buffs);
    let (free_tx, free_rx) = crossbeam::channel::bounded::<(String, Vec<u8>)>(n_buffs);

    for _ in 0..n_buffs {
        free_tx
            .send((String::new(), Vec::with_capacity(initial_buff_size)))
            .unwrap();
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

        for i in 0..zip.len() {
            // automatically create workers depending on
            // - CPU usage
            // - how full is the database insertion queue
            // - how full is the free buffer queue

            let mut will_create_new_worker: bool = true;

            if workers.len() >= 4 {
                will_create_new_worker = false;
                // println!("Not creating new worker due to max workers reached: {}", workers.len());
            }

            // sys.refresh_cpu_usage();
            // let avg: f32 = sys.global_cpu_usage();

            // if avg > 95.0 {
            //     will_create_new_worker = false;
            //     // println!("Not creating new worker due to high CPU usage: {}%", avg);
            // }

            // if db_work_tx.len() > 50 {
            //     will_create_new_worker = false;
            //     // println!("Not creating new worker due to high database queue length: {}", db_work_tx.len());
            // }

            // if free_rx.len() < 50 {
            //     will_create_new_worker = false;
            //     // println!("Not creating new worker due to low free buffer queue length: {}", free_rx.len());
            // }

            if will_create_new_worker {
                let rx = work_rx.clone();
                let ret_tx = free_tx.clone();

                let db_tx = db_work_tx.clone();

                // println!(
                //     "Creating new worker with id: {}. Current CPU usage: {}%. Database queue length: {}. Free buffer queue length: {}.",
                //     worker_id,
                //     avg,
                //     db_work_tx.len(),
                //     free_rx.len()
                // );

                workers.push(std::thread::spawn(move || {
                    while let Ok(mut buf) = rx.recv() {
                        // println!("Worker {worker_id} read: {}", buf.0);

                        // wait for free db

                        // these are going to either transmit to the database or directly use the connection...
                        if buf.0.ends_with("-rdv.dat") {
                            // wait for a free buffer
                            let rdv_buf;

                            rdv_buf = ber::decode(&buf.1).unwrap();
                            // println!("Worker {worker_id} parsed rdv: {:?}", rdv);

                            // send to db
                            db_tx.send(rdv_buf).unwrap();
                        }

                        // transmit the cleared buffer back to the free channel
                        buf.0.clear();
                        buf.1.clear();

                        let _ = ret_tx.send(buf);

                        // wait 1s for testing
                        // std::thread::sleep(std::time::Duration::from_secs(1));
                    }
                }));
                worker_count.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            }

            let mut file = zip.by_index(i)?;
            let name = file.name()?.to_string();

            // if name.ends_with("-rdv.dat") | name.ends_with("-log.jez") {
            if name.ends_with("-rdv.dat") {
                // only rdv for now
                // println!("Found file: {}", name);
                // get a free buffer from the free channel
                let mut buf = free_rx.recv().unwrap();
                // read the file into the buffer
                file.read_to_end(&mut buf.1).unwrap();
                buf.0 = name;
                // send the buffer to the work channel
                work_tx.send(buf).unwrap();
            }
        }
    }

    drop(work_rx);
    drop(work_tx);
    drop(free_rx);
    drop(free_tx);

    monitor_stop_tx
        .send(())
        .map_err(|_| "Queue monitor thread stopped unexpectedly")?;
    monitor_handle
        .join()
        .map_err(|_| "Queue monitor thread panicked")?;

    for worker in workers {
        worker.join().map_err(|_| "RDV worker thread panicked")?;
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

fn expand_zip_patterns(patterns: &[String]) -> Result<Vec<PathBuf>, Box<dyn std::error::Error>> {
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

fn main() {
    let start = std::time::Instant::now();
    let args = Args::parse();
    let zip_archives =
        expand_zip_patterns(&args.zip_archives).expect("Failed to expand zip archive patterns");
    let zip_archive_count = zip_archives.len();

    // create duckdb connection
    let db_path = args.db_path;

    // quit if database file already exists
    if db_path.exists() {
        panic!("Database file already exists!: {}", db_path.display());
        // remove
        // std::fs::remove_file(db_path).expect("Failed to remove existing database file");
    }

    let config = duckdb::Config::default()
        .max_memory("200MB")
        .expect("Invalid memory size")
        .threads(4)
        .expect("Invalid thread number");

    let conn = duckdb::Connection::open_with_flags(&db_path, config)
        .expect("Failed to open DuckDB connection");

    conn.execute("SET preserve_insertion_order = false;", [])
        .unwrap();

    for schema_def_file in &args.schema_def_files {
        let schema_def = std::fs::read_to_string(schema_def_file)
            .expect("Failed to read schema definition file");
        conn.execute_batch(&schema_def)
            .expect("Failed to define schema in DuckDB database");
    }

    // create communcation channel for the workers to send data to the database
    let (db_work_tx, db_work_rx) =
        crossbeam::channel::bounded::<rdv_module::EntidadeResultadoRDV>(100);

    // fill the free channel with empty buffers

    // create new thread to iterate over zip archives
    let zip_crawler_handle = std::thread::spawn(move || {
        iterate_zip_archives(&zip_archives, db_work_tx)
            .expect("Failed to iterate over zip archives");
    });

    // create new thread to receive data from workers and insert into database
    let db_inserter_handle = std::thread::spawn(move || {
        let mut entidade_resultado_rdv_stmt = conn
            .prepare(column_structs::ENTIDADE_RESULTADO_RDV_TEMPLATE)
            .unwrap();
        let mut historico_codigos_carga_adr = conn.appender("historicoCodigosCarga").unwrap();
        let mut eleicoes_adr = conn.appender("eleicoes").unwrap();
        let mut votos_cargos_adr = conn.appender("votosCargos").unwrap();
        let mut votos_adr = conn.appender("votos").unwrap();

        let mut batch = Vec::with_capacity(RDV_BUFFER_SIZE);
        while let Ok(rdv) = db_work_rx.recv() {
            batch.push(rdv);
            if batch.len() == RDV_BUFFER_SIZE {
                insert_batch(
                    &conn,
                    &batch,
                    &mut entidade_resultado_rdv_stmt,
                    &mut historico_codigos_carga_adr,
                    &mut eleicoes_adr,
                    &mut votos_cargos_adr,
                    &mut votos_adr,
                )
                .expect("Failed to insert RDV batch");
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
            )
            .expect("Failed to insert final RDV batch");
        }
    });

    db_inserter_handle
        .join()
        .expect("Database inserter thread panicked");

    println!(
        "Finished processing {} zip archives and inserting data into DuckDB database. Operation lasted {} seconds.",
        zip_archive_count,
        start.elapsed().as_secs_f64()
    );

    zip_crawler_handle
        .join()
        .expect("Zip crawler thread panicked");
}
