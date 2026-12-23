fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if let install::Next::Exit(code) = install::begin(&args) {
        std::process::exit(code);
    }
    readings::start(|| true);
    println!("{:?}", readings::snapshot());
}
