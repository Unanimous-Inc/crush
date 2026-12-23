mod cdc;
mod cli;
mod container;
mod crc;
mod engine;
mod fstime;
mod hash;
mod progress;
mod sys;
mod varint;
mod walk;

fn main() {
    let argv: Vec<String> = std::env::args().skip(1).collect();
    if argv.first().map(|s| s.as_str()) == Some("info") {
        if let Err(e) = cli::info() {
            eprintln!("crush: {}", e.msg);
            std::process::exit(e.code);
        }
        return;
    }
    match cli::run(&argv) {
        Ok(()) => {}
        Err(e) => {
            eprintln!("crush: {}", e.msg);
            std::process::exit(e.code);
        }
    }
}
