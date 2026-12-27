//! Job Object على ويندوز: كل عملية فرعية مقيمة (whisper-server، خوادم MCP المحلية) تُربط به
//! فتموت مع نترون حتى لو أُغلق قسراً. كان `kill_on_drop` لا يعمل عند القتل القسري
//! فبقي whisper-server يتيماً يحجز ذاكرة البطاقة.

/// يمنع نافذة طرفية سوداء من الظهور عند تشغيل أداة سطر أوامر (نترون يعمل بلا طرفية خاصة به).
pub(crate) trait NoWindow {
    fn no_window(&mut self) -> &mut Self;
}

impl NoWindow for std::process::Command {
    fn no_window(&mut self) -> &mut Self {
        #[cfg(windows)]
        std::os::windows::process::CommandExt::creation_flags(self, 0x0800_0000);
        self
    }
}

impl NoWindow for tokio::process::Command {
    fn no_window(&mut self) -> &mut Self {
        #[cfg(windows)]
        self.creation_flags(0x0800_0000);
        self
    }
}

#[cfg(windows)]
mod imp {
    use std::sync::OnceLock;
    use windows_sys::Win32::Foundation::{CloseHandle, HANDLE};
    use windows_sys::Win32::System::JobObjects::{
        AssignProcessToJobObject, CreateJobObjectW, TerminateJobObject, JobObjectExtendedLimitInformation, SetInformationJobObject, JOBOBJECT_EXTENDED_LIMIT_INFORMATION,
        JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
    };
    use windows_sys::Win32::System::Threading::{OpenProcess, PROCESS_SET_QUOTA, PROCESS_TERMINATE};

    struct Job(HANDLE);
    unsafe impl Send for Job {}
    unsafe impl Sync for Job {}

    fn job() -> Option<&'static Job> {
        static JOB: OnceLock<Option<Job>> = OnceLock::new();
        JOB.get_or_init(|| unsafe {
            let handle = CreateJobObjectW(std::ptr::null(), std::ptr::null());
            if handle.is_null() {
                return None;
            }
            let mut info: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = std::mem::zeroed();
            info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
            let ok = SetInformationJobObject(handle, JobObjectExtendedLimitInformation, &info as *const _ as *const _, std::mem::size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32);
            if ok == 0 {
                CloseHandle(handle);
                return None;
            }
            // المقبض يبقى مفتوحاً طوال عمر العملية؛ يُغلق تلقائياً عند موتها فتُقتل الأبناء
            Some(Job(handle))
        })
        .as_ref()
    }

    /// يستأنف كل خيوط عملية أُنشئت معلّقة (CREATE_SUSPENDED).
    pub fn resume(pid: u32) -> bool {
        use windows_sys::Win32::System::Diagnostics::ToolHelp::{CreateToolhelp32Snapshot, Thread32First, Thread32Next, TH32CS_SNAPTHREAD, THREADENTRY32};
        use windows_sys::Win32::System::Threading::{OpenThread, ResumeThread, THREAD_SUSPEND_RESUME};
        unsafe {
            let snap = CreateToolhelp32Snapshot(TH32CS_SNAPTHREAD, 0);
            if snap.is_null() || snap as isize == -1 {
                return false;
            }
            let mut entry: THREADENTRY32 = std::mem::zeroed();
            entry.dwSize = std::mem::size_of::<THREADENTRY32>() as u32;
            let mut resumed = 0;
            let mut more = Thread32First(snap, &mut entry) != 0;
            while more {
                if entry.th32OwnerProcessID == pid {
                    let thread = OpenThread(THREAD_SUSPEND_RESUME, 0, entry.th32ThreadID);
                    if !thread.is_null() {
                        if ResumeThread(thread) != u32::MAX {
                            resumed += 1;
                        }
                        CloseHandle(thread);
                    }
                }
                more = Thread32Next(snap, &mut entry) != 0;
            }
            CloseHandle(snap);
            resumed > 0
        }
    }

    pub fn adopt(pid: u32) -> bool {
        let Some(job) = job() else { return false };
        unsafe {
            let process = OpenProcess(PROCESS_SET_QUOTA | PROCESS_TERMINATE, 0, pid);
            if process.is_null() {
                return false;
            }
            let ok = AssignProcessToJobObject(job.0, process) != 0;
            CloseHandle(process);
            ok
        }
    }

    /// Job خاص بأمر واحد: بلا KILL_ON_JOB_CLOSE (ما يُطلقه المستخدم عمداً في الخلفية يبقى بعد انتهاء الأمر)،
    /// ويُنهى بالكامل دفعة واحدة عند انتهاء المهلة.
    pub struct CommandJob(HANDLE);
    unsafe impl Send for CommandJob {}
    unsafe impl Sync for CommandJob {}

    impl CommandJob {
        pub fn for_pid(pid: u32) -> Option<Self> {
            unsafe {
                let handle = CreateJobObjectW(std::ptr::null(), std::ptr::null());
                if handle.is_null() {
                    return None;
                }
                let job = CommandJob(handle);
                let process = OpenProcess(PROCESS_SET_QUOTA | PROCESS_TERMINATE, 0, pid);
                if process.is_null() {
                    return None;
                }
                let ok = AssignProcessToJobObject(job.0, process) != 0;
                CloseHandle(process);
                ok.then_some(job)
            }
        }

        pub fn terminate(&self) -> bool {
            unsafe { TerminateJobObject(self.0, 1) != 0 }
        }
    }

    impl Drop for CommandJob {
        fn drop(&mut self) {
            unsafe { CloseHandle(self.0) };
        }
    }
}

/// شجرة عمليات أمر واحد. على ويندوز: Job Object يُنهي الأحفاد ذرياً (taskkill /T يفوته بعضهم تحت الحمل).
pub struct CommandJob {
    #[cfg(windows)]
    inner: Option<imp::CommandJob>,
}

impl CommandJob {
    pub fn for_pid(pid: Option<u32>) -> Self {
        #[cfg(windows)]
        {
            CommandJob { inner: pid.and_then(imp::CommandJob::for_pid) }
        }
        #[cfg(not(windows))]
        {
            let _ = pid;
            CommandJob {}
        }
    }

    /// ينهي كل عمليات الأمر. يعيد false إن لم يوجد Job (فيكمل المستدعي بـ taskkill).
    pub fn terminate(&self) -> bool {
        #[cfg(windows)]
        {
            self.inner.as_ref().is_some_and(|job| job.terminate())
        }
        #[cfg(not(windows))]
        {
            false
        }
    }
}

/// حارس شجرة عمليات: إن أُسقط قبل `disarm` (إلغاء المهمة يُسقط مستقبلها) أنهى الشجرة كلها.
/// kill_on_drop يقتل الابن المباشر فقط؛ أدوات سطر الأوامر تشغّل node وأحفاداً كانت تبقى تعمل بعد «إلغاء».
pub struct TreeGuard {
    job: CommandJob,
    armed: bool,
}

/// علم إنشاء عملية معلّقة: تُضم إلى Job قبل أن تُطلق أي حفيد (وإلا أفلت الأحفاد المبكرون من الإلغاء).
pub const CREATE_SUSPENDED: u32 = 0x0000_0004;

impl TreeGuard {
    pub fn new(pid: Option<u32>) -> Self {
        Self { job: CommandJob::for_pid(pid), armed: true }
    }

    /// لعملية أُنشئت بـ CREATE_SUSPENDED: تُضم إلى Job ثم تُستأنف. يفشل إن تعذّر الضم أو الاستئناف
    /// (لا تُترك عملية معلّقة ولا عملية خارج الشجرة).
    pub fn adopt_suspended(pid: Option<u32>) -> Result<Self, String> {
        let guard = Self::new(pid);
        #[cfg(windows)]
        {
            if guard.job.inner.is_none() {
                return Err("could not place the process in a job object".into());
            }
            if !pid.is_some_and(imp::resume) {
                guard.job.terminate();
                return Err("could not resume the suspended process".into());
            }
        }
        Ok(guard)
    }

    /// انتهت العملية طبيعياً: ما أطلقته عمداً في الخلفية يبقى.
    pub fn disarm(mut self) {
        self.armed = false;
    }
}

impl Drop for TreeGuard {
    fn drop(&mut self) {
        if self.armed {
            self.job.terminate();
        }
    }
}

/// يربط عملية فرعية بعمر نترون. يعيد true عند النجاح (false على غير ويندوز).
pub fn adopt(pid: Option<u32>) -> bool {
    #[cfg(windows)]
    {
        pid.is_some_and(imp::adopt)
    }
    #[cfg(not(windows))]
    {
        let _ = pid;
        false
    }
}

#[cfg(test)]
mod tests {
    #[cfg(windows)]
    #[test]
    fn child_processes_join_the_job() {
        let child = std::process::Command::new("cmd").args(["/C", "ping -n 3 127.0.0.1 >NUL"]).spawn().unwrap();
        assert!(super::adopt(Some(child.id())));
        let mut child = child;
        let _ = child.kill();
    }
}

#[cfg(all(test, windows))]
mod tree_guard_tests {
    use super::*;

    fn alive(pid: u32) -> bool {
        let out = std::process::Command::new("tasklist").args(["/FI", &format!("PID eq {pid}"), "/NH"]).output().unwrap();
        String::from_utf8_lossy(&out.stdout).contains(&pid.to_string())
    }

    /// إسقاط المهمة يُنهي الأحفاد أيضاً.
    #[test]
    fn dropping_an_armed_guard_kills_grandchildren() {
        let pidfile = std::env::temp_dir().join(format!("netron_tree_{}.txt", std::process::id()));
        let script = format!("$p = Start-Process ping -ArgumentList '-n','60','127.0.0.1' -PassThru -WindowStyle Hidden; $p.Id | Out-File -Encoding ascii '{}'; Start-Sleep 60", pidfile.display());
        use std::os::windows::process::CommandExt;
        let mut child = std::process::Command::new("powershell.exe").args(["-NoProfile", "-Command", &script]).creation_flags(CREATE_SUSPENDED).spawn().unwrap();
        let guard = TreeGuard::adopt_suspended(Some(child.id())).expect("adopted and resumed");
        let mut grandchild = None;
        for _ in 0..100 {
            if let Some(pid) = std::fs::read_to_string(&pidfile).ok().and_then(|t| t.trim().parse::<u32>().ok()) { grandchild = Some(pid); break; }
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
        let grandchild = grandchild.expect("grandchild started");
        assert!(alive(grandchild));
        drop(guard);
        std::thread::sleep(std::time::Duration::from_millis(500));
        assert!(!alive(grandchild), "the grandchild survived the cancel");
        let _ = child.kill();
        let _ = child.wait();
        let _ = std::fs::remove_file(pidfile);
    }
}
