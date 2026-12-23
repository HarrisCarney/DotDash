//! Prints every reading once a second: `cargo run -p readings --example show [seconds]`.
fn main() {
    let seconds = std::env::args().nth(1).and_then(|s| s.parse().ok()).unwrap_or(5);
    readings::start(|| true);
    for _ in 0..seconds {
        std::thread::sleep(std::time::Duration::from_secs(1));
        println!("{:?}", readings::snapshot());
    }
}
