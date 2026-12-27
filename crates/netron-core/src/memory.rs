/**
 * ذاكرة محلية على شكل بيان. التصميم (عقد، وسوم، روابط، حقن في دورة المستخدم)
 * مستوحى من jcode (رخصة MIT). الاسترجاع هنا تداخل كلمات على الجهاز، بلا خدمة بعيدة.
 */
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::Path;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MemoryNode {
    pub id: String,
    pub content: String,
    pub tags: Vec<String>,
    pub scope: String,
    pub strength: u32,
    pub active: bool,
    pub created_at: String,
    pub updated_at: String,
    /// من كتبها: user (المستخدم صراحة) أو agent (استنتاج الوكيل). فارغ = ملف قديم.
    /// ما قاله المستخدم بنفسه أوثق ويتقدم في الاسترجاع (تصميم مستوحى من jcode).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub source: String,
    /// الذكرى التي حلّت محلها (تصحيح حقيقة قديمة) — تبقى للتاريخ لكنها غير فعالة.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub superseded_by: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
struct MemoryFile {
    nodes: Vec<MemoryNode>,
}

#[derive(Debug, Clone)]
pub struct MemoryStore {
    path: std::path::PathBuf,
    file: MemoryFile,
}

impl MemoryStore {
    pub fn open(path: &Path) -> Self {
        let nodes: Vec<MemoryNode> = match crate::fsx::load_json::<serde_json::Value>(path) {
            serde_json::Value::Null => Vec::new(),
            mut value => match value.get_mut("nodes").map(serde_json::Value::take) {
                Some(serde_json::Value::Array(items)) => crate::fsx::salvage(path, items),
                _ => {
                    crate::fsx::set_aside(path, "no memory list", true);
                    Vec::new()
                }
            },
        };
        // «انسَ» في إصدارات سابقة كان يخفي الذكرى فقط: ما نُسي يُحذف فعلاً؛ وما استُبدل بتصحيح يبقى للتاريخ
        let nodes = nodes.into_iter().filter(|n| n.active || n.superseded_by.is_some()).collect();
        Self { path: path.to_path_buf(), file: MemoryFile { nodes } }
    }

    pub fn save(&self) -> std::io::Result<()> {
        if let Some(parent) = self.path.parent() {
            fs::create_dir_all(parent)?;
        }
        // ذري، وخطأ التسلسل لا يكتب «{}» فوق الذاكرة
        let bytes = serde_json::to_vec_pretty(&self.file).map_err(std::io::Error::other)?;
        crate::fsx::write_atomic(&self.path, &bytes)
    }

    pub fn all(&self) -> Vec<MemoryNode> {
        self.file.nodes.iter().filter(|node| node.active).cloned().collect()
    }

    /// ما يضيفه المستخدم يدوياً.
    pub fn remember(&mut self, content: &str, tags: &[String], scope: &str) -> MemoryNode {
        self.remember_from(content, tags, scope, "user")
    }

    /// يحفظ ذكرى مع مصدرها؛ التكرار المطابق يعزّز القائمة بدل نسخها، ومصدر «user» يرقّيها.
    pub fn remember_from(&mut self, content: &str, tags: &[String], scope: &str, source: &str) -> MemoryNode {
        let content = content.trim().to_string();
        let scope = if scope.is_empty() { "global" } else { scope };
        if let Some(existing) = self.file.nodes.iter_mut().find(|node| node.active && node.scope == scope && node.content == content) {
            existing.strength += 1;
            existing.updated_at = chrono::Utc::now().to_rfc3339();
            if source == "user" {
                existing.source = "user".into();
            }
            for tag in tags {
                if !existing.tags.contains(tag) {
                    existing.tags.push(tag.clone());
                }
            }
            return existing.clone();
        }
        let node = MemoryNode {
            id: format!("mem_{}", &uuid::Uuid::new_v4().to_string()[..8]),
            content,
            tags: tags.to_vec(),
            scope: scope.to_string(),
            strength: 1,
            active: true,
            created_at: chrono::Utc::now().to_rfc3339(),
            updated_at: chrono::Utc::now().to_rfc3339(),
            source: source.to_string(),
            superseded_by: None,
        };
        self.file.nodes.push(node.clone());
        node
    }

    /// يصحّح حقيقة: ذكرى جديدة بنفس النطاق والوسوم تحل محل القديمة، والقديمة تُعطَّل وتُربط بها.
    /// (كان التصحيح يترك الحقيقتين المتناقضتين فعّالتين معاً.)
    pub fn supersede(&mut self, old_id: &str, content: &str, source: &str) -> Result<MemoryNode, String> {
        let (scope, tags) = self.file.nodes.iter().find(|n| n.id == old_id && n.active).map(|n| (n.scope.clone(), n.tags.clone())).ok_or("Memory not found.")?;
        if content.trim().is_empty() {
            return Err("content is required.".into());
        }
        let node = self.remember_from(content, &tags, &scope, source);
        if node.id != old_id {
            if let Some(old) = self.file.nodes.iter_mut().find(|n| n.id == old_id) {
                old.active = false;
                old.superseded_by = Some(node.id.clone());
                old.updated_at = chrono::Utc::now().to_rfc3339();
            }
        }
        Ok(node)
    }

    /// يحذف الذكرى نهائياً مع كل نسخها السابقة التي حلّت محلها (لا يبقى نصها على القرص).
    pub fn forget(&mut self, id: &str) -> bool {
        if !self.file.nodes.iter().any(|node| node.id == id && node.active) {
            return false;
        }
        let mut gone = vec![id.to_string()];
        while let Some(target) = gone.pop() {
            gone.extend(self.file.nodes.iter().filter(|n| n.superseded_by.as_deref() == Some(&target) && n.id != target).map(|n| n.id.clone()));
            self.file.nodes.retain(|n| n.id != target);
        }
        true
    }

    /// نص ذكرى فعّالة مرئية في هذا النطاق (لبطاقة الموافقة، ولمنع تعديل ذاكرة مشروع آخر).
    pub fn content_in(&self, id: &str, project_scope: Option<&str>) -> Option<String> {
        self.file.nodes.iter().find(|n| n.id == id && n.active && visible(&n.scope, project_scope)).map(|n| n.content.clone())
    }

    pub fn recall(&self, query: &str, limit: usize) -> Vec<MemoryNode> {
        self.recall_in(query, limit, None)
    }

    /// استرجاع مقيّد بالنطاق: العام دائماً، ونطاق المشروع المعطى فقط (لا تتسرب ذاكرة مشروع لآخر).
    pub fn recall_in(&self, query: &str, limit: usize, project_scope: Option<&str>) -> Vec<MemoryNode> {
        // استرجاع بالكلمات المفتاحية فقط (بلا تضمينات) ومسح خطي لكل الذكريات: كلمات السؤال تُحسب
        // مرة واحدة لا لكل ذكرى، والنسخ للمطابِق فقط. سؤال بلا كلمات مفتاحية يخرج فوراً.
        let q = keywords(query);
        if q.is_empty() || limit == 0 {
            return Vec::new();
        }
        let mut scored: Vec<(f32, MemoryNode)> = self
            .file
            .nodes
            .iter()
            .filter(|node| node.active && visible(&node.scope, project_scope))
            .map(|node| (score_keywords(&q, &node.content, &node.tags), node))
            .filter(|(value, _)| *value >= 0.34)
            .map(|(value, node)| (value, node.clone()))
            // ما قاله المستخدم بنفسه يتقدم على استنتاج الوكيل عند تقارب التطابق
            .map(|(value, node)| (if node.source == "user" { value + 0.1 } else { value }, node))
            .collect();
        scored.sort_by(rank);
        scored.into_iter().take(limit).map(|(_, node)| node).collect()
    }
}

/// هل الذاكرة مرئية في هذا النطاق؟ ذاكرة المشاريع الأخرى مخفية.
pub fn visible(scope: &str, project_scope: Option<&str>) -> bool {
    !scope.starts_with("project:") || Some(scope) == project_scope
}

/// ذكريات النطاق (للعرض والسرد).
impl MemoryStore {
    pub fn all_in(&self, project_scope: Option<&str>) -> Vec<MemoryNode> {
        self.all().into_iter().filter(|node| visible(&node.scope, project_scope)).collect()
    }
}

/// درجة التطابق بين السؤال والذكرى (0..1).
/// كانت = الكلمات المطابقة ÷ كل كلمات السؤال، فجملة عادية طويلة لا تسترجع شيئاً أبداً،
/// والعربية تفشل بسبب «ال» والهمزات. الآن: كلمات مطبّعة بلا حشو، مطابقة جذع/بادئة،
/// والقسمة على المجموعة الأصغر (ما غطته الذكرى من السؤال أو العكس).
pub fn score(query: &str, content: &str, tags: &[String]) -> f32 {
    score_keywords(&keywords(query), content, tags)
}

/// مثل `score` لكن بكلمات سؤال محسوبة مسبقاً.
fn score_keywords(q: &[String], content: &str, tags: &[String]) -> f32 {
    if q.is_empty() {
        return 0.0;
    }
    let mut hay = keywords(content);
    for tag in tags {
        hay.extend(keywords(tag));
    }
    hay.sort();
    hay.dedup();
    if hay.is_empty() {
        return 0.0;
    }
    let hits = q.iter().filter(|token| hay.iter().any(|item| related(token, item))).count();
    if hits == 0 {
        return 0.0;
    }
    // القسمة على الأصغر بحد أقصى 4: كلمتان مشتركتان في جملة طويلة كافيتان، وكلمة شائعة وحدها لا
    let mut value = hits as f32 / q.len().min(hay.len()).clamp(1, 4) as f32;
    if tags.iter().any(|tag| tag == "pin" || tag == "preference") {
        value += 0.25;
    }
    value.min(1.0)
}

/// كلمتان مرتبطتان: متطابقتان، أو تشتركان في بادئة طويلة (briefing/briefings، مشروع/مشروعات).
fn related(a: &str, b: &str) -> bool {
    if a == b {
        return true;
    }
    let (short, long) = if a.chars().count() <= b.chars().count() { (a, b) } else { (b, a) };
    short.chars().count() >= 4 && long.starts_with(short)
}

/// كلمات مفتاحية فريدة مطبّعة بلا كلمات حشو.
fn keywords(value: &str) -> Vec<String> {
    let mut out: Vec<String> = tokens(value).into_iter().filter(|t| !STOPWORDS.contains(&t.as_str())).collect();
    out.sort();
    out.dedup();
    out
}

const STOPWORDS: &[&str] = &[
    "the", "and", "for", "you", "your", "are", "is", "was", "this", "that", "with", "what", "how", "can", "please", "about", "from", "to", "of", "in", "on", "my", "me", "it", "do", "an", "be", "we", "us", "or", "at", "as", "by",
    "في", "من", "على", "الى", "عن", "مع", "هل", "ما", "ماذا", "كيف", "هذا", "هذه", "ذلك", "التي", "الذي", "او", "ان", "هي", "هو", "لا", "نعم", "انا", "انت", "لي", "لك", "يا", "قد", "كل", "بعد", "قبل", "عند", "ثم", "لو", "اذا",
];

fn tokens(value: &str) -> Vec<String> {
    value
        .split(|ch: char| !ch.is_alphanumeric() && !is_arabic_mark(ch))
        .map(normalize)
        .filter(|token| token.chars().count() >= 2)
        .take(400)
        .collect()
}

fn is_arabic_mark(ch: char) -> bool {
    ('\u{064B}'..='\u{065F}').contains(&ch) || ch == '\u{0670}' || ch == '\u{0640}'
}

/// تطبيع: أحرف صغيرة، حذف التشكيل والتطويل، توحيد الألف والتاء المربوطة والياء، حذف «ال» وأخواتها.
fn normalize(token: &str) -> String {
    let mut out: String = token
        .chars()
        .filter(|ch| !is_arabic_mark(*ch))
        .map(|ch| match ch {
            'أ' | 'إ' | 'آ' | 'ٱ' => 'ا',
            'ة' => 'ه',
            'ى' => 'ي',
            'ؤ' => 'و',
            'ئ' => 'ي',
            other => other,
        })
        .flat_map(|ch| ch.to_lowercase())
        .collect();
    for prefix in ["وال", "بال", "كال", "فال", "لل", "ال"] {
        if out.starts_with(prefix) && out.chars().count() >= prefix.chars().count() + 3 {
            out = out.chars().skip(prefix.chars().count()).collect();
            break;
        }
    }
    out
}

/// ذكريات النطاق مرتبة حسب الصلة ثم القوة ثم الأحدث (لترتيب متساوي الدرجات).
fn rank(a: &(f32, MemoryNode), b: &(f32, MemoryNode)) -> std::cmp::Ordering {
    b.0.partial_cmp(&a.0)
        .unwrap_or(std::cmp::Ordering::Equal)
        .then(b.1.strength.cmp(&a.1.strength))
        .then(b.1.updated_at.cmp(&a.1.updated_at))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::env;

    #[test]
    fn reinforces_duplicates_and_recalls_a_preference() {
        let path = env::temp_dir().join(format!("netron-mem-{}.json", uuid::Uuid::new_v4()));
        let mut store = MemoryStore::open(&path);
        store.remember("User prefers Arabic briefings", &["preference".into()], "global");
        store.remember("User prefers Arabic briefings", &["pin".into()], "global");
        assert_eq!(store.all().len(), 1);
        assert_eq!(store.all()[0].strength, 2);
        let hits = store.recall("arabic briefing please", 5);
        assert!(hits[0].content.contains("Arabic"));
        store.save().unwrap();
        let again = MemoryStore::open(&path);
        assert_eq!(again.all().len(), 1);
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn a_normal_long_sentence_still_recalls_the_relevant_memory() {
        let mut store = MemoryStore::open(Path::new("/tmp/unused-netron-mem3.json"));
        store.remember("Production deploys of NETRON use docker compose on the VPS", &[], "global");
        store.remember("The user likes green tea", &[], "global");
        // 14 كلمة في السؤال، كلمتان فقط مطابقتان: كانت الدرجة 0.14 فلا يُسترجع شيء
        let hits = store.recall("hey can you remind me how exactly do we usually handle the deploys for netron these days", 5);
        assert_eq!(hits.len(), 1, "{hits:?}");
        assert!(hits[0].content.contains("docker"));
    }

    #[test]
    fn arabic_recall_ignores_al_and_hamza_forms() {
        let mut store = MemoryStore::open(Path::new("/tmp/unused-netron-mem4.json"));
        store.remember("مشروع أوج يستخدم قاعدة بيانات PostgreSQL", &[], "global");
        store.remember("المستخدم يحب القهوة العربية", &[], "global");
        let hits = store.recall("ما هي قاعدة البيانات في المشروع اوج؟", 5);
        assert_eq!(hits.len(), 1, "{hits:?}");
        assert!(hits[0].content.contains("PostgreSQL"));
    }

    #[test]
    fn forgotten_memory_is_not_recalled() {
        let mut store = MemoryStore::open(Path::new("/tmp/unused-netron-mem.json"));
        let node = store.remember("arabic voice", &[], "global");
        assert!(store.forget(&node.id));
        assert!(store.recall("arabic", 5).is_empty());
    }

    /// «انسَ» يعني الحذف: النص ونسخه المصححة لا تبقى في الملف.
    #[test]
    fn forgetting_erases_the_text_and_its_older_versions() {
        let path = env::temp_dir().join(format!("netron-mem-{}.json", uuid::Uuid::new_v4()));
        let mut store = MemoryStore::open(&path);
        let old = store.remember("The door code is 1111", &[], "global");
        let new = store.supersede(&old.id, "The door code is 2222", "user").unwrap();
        assert!(store.forget(&new.id));
        store.save().unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(!text.contains("1111") && !text.contains("2222"), "{text}");
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn project_memories_stay_inside_their_project() {
        let mut store = MemoryStore::open(Path::new("/tmp/unused-netron-mem2.json"));
        store.remember("deploy uses docker compose", &[], "project:a");
        store.remember("deploy notes are in the wiki", &[], "global");
        assert_eq!(store.recall_in("deploy", 5, Some("project:a")).len(), 2);
        assert_eq!(store.recall_in("deploy", 5, Some("project:b")).len(), 1, "project a must not leak into b");
        assert_eq!(store.all_in(None).len(), 1);
    }

    #[test]
    fn corrections_supersede_and_user_facts_rank_first() {
        let path = std::env::temp_dir().join(format!("netron-mem-{}.json", uuid::Uuid::new_v4()));
        let mut store = MemoryStore::open(&path);
        let old = store.remember_from("The user lives in Jeddah", &["home".into()], "global", "agent");
        let new = store.supersede(&old.id, "The user lives in Riyadh", "user").unwrap();
        let active: Vec<String> = store.all().into_iter().map(|n| n.content).collect();
        assert_eq!(active, vec!["The user lives in Riyadh".to_string()], "contradicting fact is retired");
        let saved = store.file.nodes.iter().find(|n| n.id == old.id).unwrap();
        assert_eq!(saved.superseded_by.as_deref(), Some(new.id.as_str()));
        assert_eq!(new.tags, vec!["home".to_string()], "tags carry over");
        assert!(store.supersede("mem_missing", "x", "user").is_err());

        // تعزيز: نفس الحقيقة من المستخدم ترقّي مصدرها
        let a = store.remember_from("Prefers Arabic replies", &[], "global", "agent");
        let b = store.remember("Prefers Arabic replies", &[], "global");
        assert_eq!((a.id == b.id, b.strength, b.source.as_str()), (true, 2, "user"));
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn old_files_without_new_fields_still_load() {
        let path = std::env::temp_dir().join(format!("netron-mem-{}.json", uuid::Uuid::new_v4()));
        std::fs::write(&path, r#"{"nodes":[{"id":"mem_1","content":"likes tea","tags":[],"scope":"global","strength":1,"active":true,"createdAt":"x","updatedAt":"x"}]}"#).unwrap();
        let store = MemoryStore::open(&path);
        assert_eq!(store.all().len(), 1);
        assert_eq!(store.all()[0].source, "");
        let _ = std::fs::remove_file(path);
    }
}

