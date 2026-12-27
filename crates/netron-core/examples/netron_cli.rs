//! تشغيل أوامر NETRON من سطر الأوامر دون بناء تطبيق سطح المكتب:
//! `cargo run -p netron-core --example netron_cli -- talk --seconds 60`
fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if let Err(err) = netron_core::cli::run(&args) {
        eprintln!("{err}");
        std::process::exit(1);
    }
}
