//! أداة البريد للوكيل: قراءة وتلخيص فقط. قراءة بريد المستخدم تمر على بوابة الموافقة
//! (خطورة متوسطة) ما لم يسمح بها المستخدم دائماً من سياسة الأدوات.

use serde_json::Value;

use super::{allow, ToolHost};
use crate::permissions::Risk;

/// إرسال فعلي (ليس مسودة) من حساب Outlook المربوط، بموافقة حسب سياسة الأدوات.
pub async fn send_email(host: &ToolHost, args: &Value) -> Result<String, String> {
    let to = args["to"].as_str().unwrap_or("").trim();
    let subject = args["subject"].as_str().unwrap_or("").trim();
    let body = args["body"].as_str().unwrap_or("");
    if to.is_empty() || !to.contains('@') {
        return Err("A recipient email address is required (read it from the file or ask the user).".into());
    }
    if body.trim().is_empty() && subject.is_empty() {
        return Err("The email needs a subject or a body.".into());
    }
    if crate::email::senders(&crate::email::accounts(&host.home)).is_empty() {
        // بلا حساب مربوط: تطبيق Outlook المثبت يرسل بنفسه (كان الإرسال مستحيلاً والتطبيق مفتوح أمام المستخدم)
        if local_app_can_send() {
            let subject = super::outlook_app::subject_or_body(subject, body);
            allow(host, "send_email", SEND_RISK, &format!("{}
Via: the local Outlook app", send_prompt(to, &subject, body))).await?;
            return super::outlook_app::send(to, &subject, body).await;
        }
        // يُفحص قبل الموافقة: لا نطلب موافقة على شيء لن يحدث
        return crate::email::send(&host.home, None, to, subject, body).await;
    }
    // الإرسال لا رجعة فيه: خطير، يُسأل دائماً حتى مع سياسة «allow»
    allow(host, "send_email", SEND_RISK, &send_prompt(to, subject, body)).await?;
    let from = crate::email::send(&host.home, args["from"].as_str(), to, subject, body).await?;
    Ok(format!("SENT: the email was really sent from {from} to {to} (subject: {subject}) and saved in Sent Items."))
}

/// الإرسال عبر التطبيق المحلي: ويندوز + mailto يفتح Outlook، ولا يحدث في الاختبارات (NETRON_NO_LAUNCH).
fn local_app_can_send() -> bool {
    cfg!(windows) && std::env::var_os("NETRON_NO_LAUNCH").is_none() && super::web::outlook_handles_mailto()
}

/// نص الموافقة على الإرسال: كل مستلم في سطر وعددهم والنص نفسه، فلا يُخفى مستلم أو محتوى.
fn send_prompt(to: &str, subject: &str, body: &str) -> String {
    let list: Vec<&str> = to.split([',', ';']).map(str::trim).filter(|s| !s.is_empty()).collect();
    let lines: Vec<String> = list.iter().map(|r| format!("  • {r}")).collect();
    format!("SEND email to {} recipients:\n{}\nSubject: {subject}\n---\n{body}", list.len(), lines.join("\n"))
}

pub async fn email(host: &ToolHost, args: &Value) -> Result<String, String> {
    let action = args["action"].as_str().unwrap_or("list");
    let account = args["account"].as_str();
    match action {
        "read" => {
            let id = args["id"].as_str().filter(|s| !s.trim().is_empty()).ok_or("email read needs the id from email list.")?;
            allow(host, "email", Risk::Moderate, &format!("Read one email message ({id})")).await?;
            let (acc, m) = crate::email::read(&host.home, account, id).await?;
            Ok(crate::email::render(&[(acc, Ok(vec![m]))], 8_000))
        }
        _ => {
            let limit = args["limit"].as_u64().unwrap_or(10) as usize;
            let unread = args["unread_only"].as_bool().unwrap_or(false);
            let query = args["query"].as_str();
            allow(host, "email", Risk::Moderate, &format!("Read your inbox ({} latest{}){}", limit.clamp(1, 25), if unread { ", unread" } else { "" }, query.map(|q| format!("\nSearch: {q}")).unwrap_or_default())).await?;
            let results = crate::email::list(&host.home, account, limit, unread, query).await?;
            Ok(crate::email::render(&results, 400))
        }
    }
}

/// خطورة إرسال بريد فعلي.
pub(crate) const SEND_RISK: Risk = Risk::Dangerous;

#[cfg(test)]
mod tests {
    #[test]
    fn send_approval_shows_every_recipient_and_the_body() {
        let body = format!("{} secret payload", "x".repeat(5_000));
        let p = super::send_prompt("a@x.com; evil@y.com", "Hi", &body);
        assert!(p.contains("a@x.com") && p.contains("evil@y.com") && p.contains("2 recipients") && p.contains("secret payload"), "{p}");
    }

    #[test]
    fn sending_mail_is_dangerous() {
        assert_eq!(super::SEND_RISK, crate::permissions::Risk::Dangerous);
    }
}
