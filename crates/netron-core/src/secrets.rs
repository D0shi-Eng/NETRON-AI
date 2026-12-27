/**
 * تخزين المفاتيح: سلسلة مفاتيح النظام أولاً، ثم ملف AES-256-GCM.
 * مفتاح الملف عشوائي ومحمي بـ DPAPI لحساب ويندوز (كان مشتقاً من اسم الجهاز والمستخدم فيفكه أي أحد يعرفهما).
 */
use aes_gcm::aead::{Aead, KeyInit};
use aes_gcm::{Aes256Gcm, Nonce};
use base64::Engine;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SecretBackend {
    Keyring,
    File,
}

pub struct SecretStore {
    pub backend: SecretBackend,
    file: PathBuf,
    salt: PathBuf,
    /// مفتاح الملف العشوائي محمياً بـ DPAPI.
    key: PathBuf,
    index: PathBuf,
    /// بادئة أسماء سلسلة المفاتيح: فارغة لمجلد ‎.netron‎ الحقيقي، ومميزة لأي مجلد آخر
    /// حتى لا تقرأ الاختبارات أو نسخ تجريبية مفاتيح المستخدم الحقيقية أو تكتب فوقها.
    scope: String,
}

fn scope_for(dir: &Path) -> String {
    if dir.file_name().and_then(|n| n.to_str()) == Some(".netron") {
        return String::new();
    }
    // FNV-1a ثابت عبر الإصدارات (DefaultHasher قد يتغير)
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in dir.to_string_lossy().to_lowercase().bytes() {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    format!("h{hash:016x}:")
}

#[derive(Serialize, Deserialize)]
struct Envelope {
    iv: String,
    tag_and_data: String,
}

impl SecretStore {
    pub fn open(dir: &Path) -> Self {
        let _ = fs::create_dir_all(dir);
        let file = dir.join("secrets.enc");
        let salt = dir.join("secret.salt");
        let index = dir.join("secret-index.json");
        let key = dir.join("secret.key");
        let scope = scope_for(dir);
        if keyring_works() {
            return Self { backend: SecretBackend::Keyring, file, salt, key, index, scope };
        }
        Self { backend: SecretBackend::File, file, salt, key, index, scope }
    }

    pub fn open_file(dir: &Path) -> Self {
        let _ = fs::create_dir_all(dir);
        Self {
            backend: SecretBackend::File,
            file: dir.join("secrets.enc"),
            salt: dir.join("secret.salt"),
            key: dir.join("secret.key"),
            index: dir.join("secret-index.json"),
            scope: scope_for(dir),
        }
    }

    fn entry_name(&self, account: &str) -> String {
        format!("{}{account}", self.scope)
    }

    /// القراءة تبحث في الموضعين دائماً: فحص سلسلة المفاتيح عند الإقلاع قد يفشل عابراً
    /// فيُفتح المخزن «ملفاً» بينما المفتاح محفوظ في سلسلة المفاتيح من تشغيل سابق.
    pub fn get(&self, account: &str) -> Option<String> {
        keyring_get(&self.entry_name(account)).or_else(|| self.file_get(account))
    }

    pub fn set(&self, account: &str, value: &str) -> Result<(), String> {
        match self.backend {
            SecretBackend::Keyring => {
                // نتحقق بقراءة من مدخل جديد: مخزن وهمي أو مقفل يقبل الكتابة ثم يفقدها
                let name = self.entry_name(account);
                if keyring_set(&name, value).is_ok() && keyring_get(&name).as_deref() == Some(value) {
                    self.remember_name(account);
                    return Ok(());
                }
                // قيمة قديمة في سلسلة المفاتيح كانت ستحجب الجديدة لأن القراءة تبدأ بها
                let _ = keyring_delete(&name);
                self.file_set(account, value)
            }
            SecretBackend::File => {
                let _ = keyring_delete(&self.entry_name(account));
                self.file_set(account, value)
            }
        }
    }

    /// الحذف من الموضعين دائماً، مع التحقق من سلسلة المفاتيح (خطأ عابر كان يُبقي المفتاح بعد «حذفه»).
    pub fn delete(&self, account: &str) -> Result<(), String> {
        let name = self.entry_name(account);
        // الحذف يُنفَّذ دائماً ثم يُتحقق منه (لا نعتمد على قراءة سابقة قد تفشل عابراً)
        let mut gone = false;
        for _ in 0..3 {
            let _ = keyring_delete(&name);
            gone = keyring_get(&name).is_none();
            if gone {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        if !gone {
            return Err(format!("Could not remove the {account} key from Windows Credential Manager."));
        }
        let mut map = self.read_map_checked()?;
        if map.remove(account).is_some() {
            self.write_map(&map)?;
        }
        let names: Vec<String> = self.accounts().into_iter().filter(|name| name != account).collect();
        self.write_names(&names);
        Ok(())
    }

    pub fn accounts(&self) -> Vec<String> {
        crate::fsx::load_json(&self.index)
    }

    /// الحسابات التي يمكن قراءة مفتاحها فعلاً؛ فهرس الأسماء وحده قد يكذب إن ضاع المفتاح.
    pub fn available(&self) -> Vec<String> {
        let map = self.read_map();
        self.accounts()
            .into_iter()
            .filter(|name| map.contains_key(name) || keyring_get(&self.entry_name(name)).is_some())
            .collect()
    }

    fn remember_name(&self, account: &str) {
        let mut names = self.accounts();
        if !names.iter().any(|name| name == account) {
            names.push(account.to_string());
            self.write_names(&names);
        }
    }

    fn write_names(&self, names: &[String]) {
        let _ = crate::fsx::write_atomic(&self.index, serde_json::to_string_pretty(names).unwrap_or_else(|_| "[]".into()).as_bytes());
    }

    fn file_get(&self, account: &str) -> Option<String> {
        self.read_map().get(account).cloned()
    }

    fn file_set(&self, account: &str, value: &str) -> Result<(), String> {
        // قراءة «مُتحقَّقة»: ملف لا يمكن فكه لا يُكتب فوقه أبداً (كان مفتاح جديد يُولَّد بصمت فتضيع الأسرار)
        let mut map = self.read_map_checked()?;
        map.insert(account.to_string(), value.to_string());
        self.write_map(&map)?;
        self.remember_name(account);
        Ok(())
    }

    fn read_map(&self) -> SecretMap {
        self.read_map_checked().unwrap_or_default()
    }

    /// يفك الملف بالمفتاح المحمي، أو بالاشتقاق القديم (اسم الجهاز) ثم يرحّله فوراً إلى المفتاح المحمي.
    fn read_map_checked(&self) -> Result<SecretMap, String> {
        if !self.file.exists() {
            return Ok(SecretMap::new());
        }
        if let Some(key) = load_key(&self.key) {
            if let Some(map) = decrypt_with(&self.file, &key) {
                return Ok(map);
            }
        }
        // ترحيل الإصدارات السابقة كلما وُجد الملح (حتى لو أُنشئ المفتاح ثم انقطع التشغيل قبل إعادة التشفير)؛
        // لا يُنشأ ملح جديد هنا، والملح يُحذف فقط بعد التحقق من أن الملف الجديد يُقرأ بالمفتاح المحمي
        if self.salt.exists() {
            for material in [machine_material(), LEGACY_MATERIAL.to_string()] {
                let legacy = derive_key(&self.salt, &material);
                if let Some(map) = decrypt_with(&self.file, &legacy) {
                    self.write_map(&map)?;
                    if load_key(&self.key).and_then(|key| decrypt_with(&self.file, &key)).as_ref() == Some(&map) {
                        let _ = fs::remove_file(&self.salt);
                    }
                    return Ok(map);
                }
            }
        }
        Err(format!(
            "{} cannot be decrypted (its key is missing or belongs to another Windows account); it was left unchanged.",
            self.file.display()
        ))
    }

    fn write_map(&self, map: &SecretMap) -> Result<(), String> {
        let key = load_or_create_key(&self.key)?;
        encrypt_to(&self.file, &key, map)
    }
}

type SecretMap = std::collections::BTreeMap<String, String>;

/// يفك ملف الأسرار بمفتاح محدد؛ None إن لم يكن المفتاح الصحيح أو كان الملف تالفاً.
fn decrypt_with(file: &Path, key: &[u8; 32]) -> Option<SecretMap> {
    let envelope: Envelope = serde_json::from_str(&fs::read_to_string(file).ok()?).ok()?;
    let blob = base64::engine::general_purpose::STANDARD.decode(envelope.tag_and_data).ok()?;
    let iv = base64::engine::general_purpose::STANDARD.decode(envelope.iv).ok()?;
    if iv.len() != 12 {
        return None;
    }
    let cipher = Aes256Gcm::new_from_slice(key).ok()?;
    let plain = cipher.decrypt(Nonce::from_slice(&iv), blob.as_ref()).ok()?;
    serde_json::from_slice(&plain).ok()
}

fn encrypt_to(file: &Path, key: &[u8; 32], map: &SecretMap) -> Result<(), String> {
    let cipher = Aes256Gcm::new_from_slice(key).map_err(|err| err.to_string())?;
    let mut iv = [0u8; 12];
    rand::RngCore::fill_bytes(&mut rand::thread_rng(), &mut iv);
    let plain = serde_json::to_vec(map).map_err(|err| err.to_string())?;
    let encrypted = cipher.encrypt(Nonce::from_slice(&iv), plain.as_ref()).map_err(|err| err.to_string())?;
    let envelope = Envelope {
        iv: base64::engine::general_purpose::STANDARD.encode(iv),
        tag_and_data: base64::engine::general_purpose::STANDARD.encode(encrypted),
    };
    let text = serde_json::to_string(&envelope).map_err(|err| err.to_string())?;
    crate::fsx::write_atomic(file, text.as_bytes()).map_err(|err| err.to_string())
}

/// مفتاح الملف: 32 بايت عشوائية محفوظة محمية بنظام التشغيل (DPAPI لحساب ويندوز الحالي).
fn load_key(path: &Path) -> Option<[u8; 32]> {
    let raw = os_unprotect(&fs::read(path).ok()?).ok()?;
    raw.try_into().ok()
}

fn load_or_create_key(path: &Path) -> Result<[u8; 32], String> {
    let existing = || load_key(path).ok_or_else(|| format!("{} cannot be unlocked by this Windows account.", path.display()));
    if path.exists() {
        return existing();
    }
    let mut key = [0u8; 32];
    rand::RngCore::fill_bytes(&mut rand::thread_rng(), &mut key);
    let protected = os_protect(&key)?;
    // إنشاء «إن لم يوجد» ذري: يُكتب ملف مؤقت كامل ثم يُربط بالاسم النهائي، والربط يفشل إن سبقنا غيرنا.
    // (إعادة التسمية كانت تكتب فوق مفتاح استخدمته عملية أخرى للتو فتضيع أسرارها)
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|err| err.to_string())?;
    }
    let tmp = path.with_file_name(format!(".secret.key.{}.tmp", uuid::Uuid::new_v4().simple()));
    crate::fsx::write_atomic(&tmp, &protected).map_err(|err| err.to_string())?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&tmp, fs::Permissions::from_mode(0o600)).map_err(|err| err.to_string())?;
    }
    let linked = fs::hard_link(&tmp, path);
    let _ = fs::remove_file(&tmp);
    match linked {
        Ok(()) => Ok(key),
        Err(err) if err.kind() == std::io::ErrorKind::AlreadyExists => existing(),
        Err(err) => Err(err.to_string()),
    }
}

#[cfg(windows)]
fn os_protect(data: &[u8]) -> Result<Vec<u8>, String> {
    dpapi(data, true)
}

#[cfg(windows)]
fn os_unprotect(data: &[u8]) -> Result<Vec<u8>, String> {
    dpapi(data, false)
}

/// DPAPI: التشفير مربوط بحساب ويندوز الحالي، فلا يفكه مستخدم آخر ولا نسخة من الملف على جهاز آخر.
#[cfg(windows)]
fn dpapi(data: &[u8], protect: bool) -> Result<Vec<u8>, String> {
    use windows_sys::Win32::Foundation::LocalFree;
    use windows_sys::Win32::Security::Cryptography::{CryptProtectData, CryptUnprotectData, CRYPTPROTECT_UI_FORBIDDEN, CRYPT_INTEGER_BLOB};
    let input = CRYPT_INTEGER_BLOB { cbData: data.len() as u32, pbData: data.as_ptr() as *mut u8 };
    let mut output = CRYPT_INTEGER_BLOB { cbData: 0, pbData: std::ptr::null_mut() };
    // SAFETY: المؤشرات صالحة طوال الاستدعاء، والذاكرة الناتجة تُنسخ ثم تُحرر بـ LocalFree كما توثق ويندوز.
    unsafe {
        let ok = if protect {
            CryptProtectData(&input, std::ptr::null(), std::ptr::null(), std::ptr::null(), std::ptr::null(), CRYPTPROTECT_UI_FORBIDDEN, &mut output)
        } else {
            CryptUnprotectData(&input, std::ptr::null_mut(), std::ptr::null(), std::ptr::null(), std::ptr::null(), CRYPTPROTECT_UI_FORBIDDEN, &mut output)
        };
        if ok == 0 || output.pbData.is_null() {
            return Err(format!("DPAPI {} failed: {}", if protect { "protect" } else { "unprotect" }, std::io::Error::last_os_error()));
        }
        let bytes = std::slice::from_raw_parts(output.pbData, output.cbData as usize).to_vec();
        LocalFree(output.pbData as _);
        Ok(bytes)
    }
}

/// خارج ويندوز لا توجد DPAPI؛ سلسلة المفاتيح هي المسار المفضل هناك، والملف بصلاحيات المالك.
#[cfg(not(windows))]
fn os_protect(data: &[u8]) -> Result<Vec<u8>, String> {
    Ok(data.to_vec())
}

#[cfg(not(windows))]
fn os_unprotect(data: &[u8]) -> Result<Vec<u8>, String> {
    Ok(data.to_vec())
}

/// مادة الاشتقاق في الإصدارات السابقة على ويندوز. للترحيل فقط: لا يُشفَّر بها شيء جديد.
const LEGACY_MATERIAL: &str = "netron-machine|user";

/// اشتقاق الإصدارات السابقة (اسم الجهاز والمستخدم). للترحيل فقط.
fn machine_material() -> String {
    let machine = fs::read_to_string("/etc/machine-id")
        .ok()
        .map(|text| text.trim().to_string())
        .or_else(|| std::env::var("COMPUTERNAME").ok())
        .unwrap_or_else(|| "netron-machine".into());
    format!("{machine}|{}", whoami())
}

fn derive_key(salt_path: &Path, material: &str) -> [u8; 32] {
    let salt = if let Ok(bytes) = fs::read(salt_path) {
        if bytes.len() >= 16 { bytes } else { fresh_salt(salt_path) }
    } else {
        fresh_salt(salt_path)
    };
    let params = scrypt::Params::new(14, 8, 1, 32).expect("معاملات scrypt صالحة");
    let mut key = [0u8; 32];
    let _ = scrypt::scrypt(material.as_bytes(), &salt[..16], &params, &mut key);
    key
}

fn fresh_salt(path: &Path) -> Vec<u8> {
    let mut salt = vec![0u8; 32];
    rand::RngCore::fill_bytes(&mut rand::thread_rng(), &mut salt);
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let _ = fs::write(path, &salt);
    salt
}

fn whoami() -> String {
    std::env::var("USER").or_else(|_| std::env::var("USERNAME")).unwrap_or_else(|_| "user".into())
}

/// يعمل المخزن فقط إن قرأ مدخلٌ جديد ما كتبه مدخلٌ آخر؛ المخزن الوهمي يحفظ داخل الكائن نفسه فقط
/// (كان هذا سبب ضياع مفتاح Gemini: يظهر «محفوظ» ثم لا يوجد عند القراءة).
fn keyring_works() -> bool {
    // نتيجة النجاح تُحفظ للعملية كلها: الفحص يكتب ويقرأ ويحذف (حتى 3 مرات) وكان يُعاد مع كل فتح للمخزن.
    // الفشل لا يُحفظ فيُعاد الفحص (بمحاولاته الثلاث) في الفتح التالي كما كان.
    if KEYRING_OK.get().is_some() {
        return true;
    }
    let works = keyring_probe_with_retry();
    if works {
        let _ = KEYRING_OK.set(());
    }
    works
}

static KEYRING_OK: std::sync::OnceLock<()> = std::sync::OnceLock::new();

fn keyring_probe_with_retry() -> bool {
    // إعادة المحاولة: فشل عابر واحد (ضغط على مدير الاعتماد) كان يحوّل المخزن إلى ملف
    (0..3).any(|attempt| {
        if attempt > 0 {
            std::thread::sleep(std::time::Duration::from_millis(40));
        }
        keyring_probe()
    })
}

/// عدد فحوص سلسلة المفاتيح الفعلية (للقياس والاختبار).
static PROBES: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

fn keyring_probe() -> bool {
    PROBES.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    // اسم فريد لكل فحص حتى لا تتسابق نسختان على المدخل نفسه
    let account = format!("__probe__{}", uuid::Uuid::new_v4().simple());
    let probe = format!("ok-{}", uuid::Uuid::new_v4());
    let written = keyring_set(&account, &probe).is_ok();
    let works = written && keyring_get(&account).as_deref() == Some(probe.as_str());
    let _ = keyring_delete(&account);
    works
}

/// قفل على مستوى العملية لكل عمليات سلسلة المفاتيح: الوصول المتزامن لمدير اعتماد ويندوز من عدة خيوط
/// غير موثوق (حذف «ناجح» ثم يعود المفتاح للظهور؛ قيس: 17 من 200 بثمانية خيوط، و0 من 200 بخيط واحد).
static KEYRING_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn keyring_guard() -> std::sync::MutexGuard<'static, ()> {
    KEYRING_LOCK.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// «لا يوجد مدخل» نهائي؛ أي خطأ آخر (عابر تحت الضغط) يُعاد حتى ثلاث مرات قبل اعتباره غياباً.
fn keyring_get(account: &str) -> Option<String> {
    let _guard = keyring_guard();
    for attempt in 0..3 {
        match keyring::Entry::new("netron", account).and_then(|entry| entry.get_password()) {
            Ok(value) => return Some(value),
            Err(keyring::Error::NoEntry) => return None,
            Err(_) if attempt < 2 => std::thread::sleep(std::time::Duration::from_millis(30)),
            Err(_) => return None,
        }
    }
    None
}

fn keyring_set(account: &str, value: &str) -> Result<(), String> {
    let _guard = keyring_guard();
    keyring::Entry::new("netron", account).map_err(|err| err.to_string())?.set_password(value).map_err(|err| err.to_string())
}

fn keyring_delete(account: &str) -> Result<(), String> {
    let _guard = keyring_guard();
    match keyring::Entry::new("netron", account).and_then(|entry| entry.delete_credential()) {
        Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
        Err(err) => Err(err.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn file_store_round_trips_a_key() {
        let dir = std::env::temp_dir().join(format!("netron-sec-{}", uuid::Uuid::new_v4()));
        let store = SecretStore::open_file(&dir);
        store.set("openai", "sk-test-value-123456").unwrap();
        assert_eq!(store.get("openai").as_deref(), Some("sk-test-value-123456"));
        assert!(store.accounts().iter().any(|name| name == "openai"));
        store.delete("openai").unwrap();
        assert!(store.get("openai").is_none());
        let _ = fs::remove_dir_all(dir);
    }

    /// المفتاح كان مشتقاً من COMPUTERNAME|USERNAME + ملح بجانب الملف، فيفكه أي أحد يعرفهما.
    #[cfg(windows)]
    #[test]
    fn the_file_key_is_random_and_os_protected_not_derived_from_the_machine_name() {
        let dir = std::env::temp_dir().join(format!("netron-sec-{}", uuid::Uuid::new_v4()));
        let store = SecretStore::open_file(&dir);
        store.set("openai", "sk-test-value-123456").unwrap();
        for material in [machine_material(), LEGACY_MATERIAL.to_string()] {
            assert!(decrypt_with(&store.file, &derive_key(&store.salt, &material)).is_none(), "a machine-name key must not open the store");
        }
        let protected = fs::read(dir.join("secret.key")).unwrap();
        let key = load_key(&dir.join("secret.key")).unwrap();
        assert!(!protected.windows(32).any(|w| w == key.as_slice()), "the key must not be stored in clear");
        assert_eq!(SecretStore::open_file(&dir).get("openai").as_deref(), Some("sk-test-value-123456"));
        let _ = fs::remove_dir_all(dir);
    }

    /// ملف قديم (مشتق من اسم الجهاز) يُقرأ مرة ثم يُعاد تشفيره بالمفتاح المحمي.
    #[cfg(windows)]
    #[test]
    fn a_legacy_file_is_migrated_to_the_protected_key() {
        let dir = std::env::temp_dir().join(format!("netron-sec-{}", uuid::Uuid::new_v4()));
        let store = SecretStore::open_file(&dir);
        let legacy = derive_key(&store.salt, LEGACY_MATERIAL);
        let mut map = SecretMap::new();
        map.insert("gemini".to_string(), "AIza-old".to_string());
        encrypt_to(&store.file, &legacy, &map).unwrap();
        assert_eq!(store.get("gemini").as_deref(), Some("AIza-old"));
        assert!(decrypt_with(&store.file, &legacy).is_none(), "the file must be re-encrypted after reading");
        assert_eq!(SecretStore::open_file(&dir).get("gemini").as_deref(), Some("AIza-old"));
        let _ = fs::remove_dir_all(dir);
    }

    /// انقطاع بين إنشاء المفتاح وإعادة التشفير كان يقفل الأسرار القديمة نهائياً.
    #[cfg(windows)]
    #[test]
    fn a_crash_during_migration_does_not_lock_the_secrets() {
        let dir = std::env::temp_dir().join(format!("netron-sec-{}", uuid::Uuid::new_v4()));
        let store = SecretStore::open_file(&dir);
        let legacy = derive_key(&store.salt, LEGACY_MATERIAL);
        let mut map = SecretMap::new();
        map.insert("gemini".to_string(), "AIza-old".to_string());
        encrypt_to(&store.file, &legacy, &map).unwrap();
        load_or_create_key(&store.key).unwrap(); // المفتاح الجديد أُنشئ ثم «انقطع التيار» قبل إعادة التشفير
        assert_eq!(SecretStore::open_file(&dir).get("gemini").as_deref(), Some("AIza-old"));
        assert!(!store.salt.exists(), "the legacy salt is removed once the file is re-encrypted");
        let _ = fs::remove_dir_all(dir);
    }

    /// عمليتان تنشئان المفتاح معاً كانت الثانية تكتب فوق مفتاح استُخدم للتشفير.
    #[cfg(windows)]
    #[test]
    fn concurrent_key_creation_yields_one_key() {
        let dir = std::env::temp_dir().join(format!("netron-sec-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("secret.key");
        let keys: Vec<[u8; 32]> = (0..8)
            .map(|_| { let p = path.clone(); std::thread::spawn(move || load_or_create_key(&p).unwrap()) })
            .collect::<Vec<_>>()
            .into_iter()
            .map(|h| h.join().unwrap())
            .collect();
        assert!(keys.iter().all(|k| k == &keys[0]), "every caller must end up with the same key");
        assert_eq!(load_key(&path).unwrap(), keys[0]);
        let _ = fs::remove_dir_all(dir);
    }

    /// فقدان ملف المفتاح كان يولّد مفتاحاً جديداً بصمت ثم يكتب فوق الأسرار القديمة.
    #[cfg(windows)]
    #[test]
    fn a_lost_key_is_an_error_and_never_overwrites_existing_secrets() {
        let dir = std::env::temp_dir().join(format!("netron-sec-{}", uuid::Uuid::new_v4()));
        let store = SecretStore::open_file(&dir);
        store.set("openai", "sk-1").unwrap();
        let before = fs::read(&store.file).unwrap();
        fs::remove_file(dir.join("secret.key")).unwrap();
        assert!(store.set("anthropic", "sk-2").is_err());
        assert_eq!(fs::read(&store.file).unwrap(), before);
        let _ = fs::remove_dir_all(dir);
    }

    /// فحص ناجح واحد يكفي العملية: فتح المخزن مرة أخرى لا يعيد الكتابة/القراءة/الحذف.
    #[test]
    fn keyring_probe_result_is_cached_after_success() {
        if !keyring_works() {
            eprintln!("keyring unavailable here; cache applies only to success");
            return;
        }
        let before = PROBES.load(std::sync::atomic::Ordering::SeqCst);
        for _ in 0..5 {
            assert!(keyring_works());
        }
        assert_eq!(PROBES.load(std::sync::atomic::Ordering::SeqCst), before);
    }

    #[test]
    fn only_the_real_home_uses_unprefixed_keyring_names() {
        assert_eq!(scope_for(Path::new("C:/Users/a/.netron")), "");
        let temp = scope_for(Path::new("C:/Temp/netron-live-1/home"));
        assert!(temp.starts_with('h') && temp.ends_with(':'));
        assert_ne!(temp, scope_for(Path::new("C:/Temp/netron-live-2/home")));
    }

    #[test]
    fn a_fresh_store_reads_what_another_store_wrote() {
        // يحاكي إعادة تشغيل التطبيق: كائن جديد يجب أن يجد المفتاح
        let dir = std::env::temp_dir().join(format!("netron-sec-{}", uuid::Uuid::new_v4()));
        let account = format!("test-{}", uuid::Uuid::new_v4());
        SecretStore::open(&dir).set(&account, "AIza-test-value").unwrap();
        let again = SecretStore::open(&dir);
        assert_eq!(again.get(&account).as_deref(), Some("AIza-test-value"));
        again.delete(&account).unwrap();
        assert!(SecretStore::open(&dir).get(&account).is_none());
        // اسم في الفهرس بلا مفتاح لا يُعرض كأنه محفوظ
        again.write_names(std::slice::from_ref(&account));
        assert!(again.available().is_empty());
        let _ = fs::remove_dir_all(dir);
    }
}

#[cfg(test)]
mod concurrency {
    use super::*;

    /// عدة خيوط تحفظ وتحذف في وقت واحد: لا مفتاح يعود للظهور بعد حذفه (كان 17 من 200 قبل القفل).
    #[test]
    fn parallel_set_and_delete_never_resurrect_a_key() {
        let handles: Vec<_> = (0..4)
            .map(|_| {
                std::thread::spawn(|| {
                    let mut resurrected = 0;
                    for _ in 0..10 {
                        let dir = std::env::temp_dir().join(format!("netron-sec-{}", uuid::Uuid::new_v4()));
                        let account = format!("test-{}", uuid::Uuid::new_v4());
                        SecretStore::open(&dir).set(&account, "v").unwrap();
                        SecretStore::open(&dir).delete(&account).unwrap();
                        if SecretStore::open(&dir).get(&account).is_some() {
                            resurrected += 1;
                        }
                        let _ = fs::remove_dir_all(dir);
                    }
                    resurrected
                })
            })
            .collect();
        let total: usize = handles.into_iter().map(|h| h.join().unwrap()).sum();
        assert_eq!(total, 0);
    }
}
