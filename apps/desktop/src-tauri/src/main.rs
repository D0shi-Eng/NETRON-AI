/**
 * إن وُجدت وسائط يُنفَّذ سطر الأوامر، وإلا تُفتح النافذة.
 */
/// الملف نفسه برنامج نافذة وسطر أوامر، فيفتح ويندوز له طرفية عند تشغيله من الاختصار.
/// تُترك الطرفية إن كانت لنترون وحده، وتبقى إن شغّله المستخدم من طرفية قائمة.
#[cfg(all(windows, not(debug_assertions)))]
fn release_own_console() {
    use windows_sys::Win32::System::Console::{FreeConsole, GetConsoleProcessList};
    let mut pids = [0u32; 2];
    // SAFETY: المؤشر والطول لمصفوفة محلية صالحة، وFreeConsole بلا معاملات.
    unsafe {
        if GetConsoleProcessList(pids.as_mut_ptr(), pids.len() as u32) == 1 {
            FreeConsole();
        }
    }
}

#[cfg(not(all(windows, not(debug_assertions))))]
fn release_own_console() {}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.is_empty() {
        release_own_console();
        netron_app::run();
    } else if let Err(err) = netron_core::cli::run(&args) {
        eprintln!("{err}");
        std::process::exit(1);
    }
}
