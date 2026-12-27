//! تنفيذ أدوات الإضافات (خوادم MCP). الخطورة:
//! مدمّرة = خطيرة (تُسأل دائماً)، وغيرها = متوسطة (تُسأل ما لم يسمح المستخدم بالأداة).
//! تلميح «للقراءة فقط» يكتبه الخادم البعيد نفسه، فلا يُوثق به لتمرير الاستدعاء بلا سؤال.

use serde_json::Value;

use super::{allow, ToolHost};
use crate::permissions::Risk;

pub async fn call(host: &ToolHost, name: &str, args: &Value) -> Result<String, String> {
    let hub = host.mcp.as_ref().ok_or("Extensions are not available here.")?;
    let (server, tool) = hub.resolve(name).await.ok_or_else(|| format!("{name} is not a connected extension tool."))?;
    let risk = mcp_risk(tool.destructive, host.read_only && !tool.read_only);
    let arguments = serde_json::to_string_pretty(args).unwrap_or_else(|_| args.to_string());
    allow(host, name, risk, &format!("{} → {}\n{arguments}", server.name, tool.name)).await?;
    // خطأ الاستدعاء لا يعني أن الإضافة غير مربوطة: كان النموذج يفهمه كذلك فيتوقف ويقول «غير متصلة»
    hub.call(&server, &tool.name, args.clone()).await.map_err(|e| {
        format!(
            "The {} extension IS connected, but this call failed: {e}\nCheck the arguments against the tool's parameters (required fields: {}) and call it again.",
            server.name,
            tool.input_schema["required"].as_array().map(|r| r.iter().filter_map(|v| v.as_str()).collect::<Vec<_>>().join(", ")).filter(|s| !s.is_empty()).unwrap_or_else(|| "none".into())
        )
    })
}

/// `may_write_in_read_only`: مهمة للقراءة فقط وأداة لا تعلن أنها للقراءة: تُسأل دائماً مثل المدمّرة.
pub(crate) fn mcp_risk(destructive: bool, may_write_in_read_only: bool) -> Risk {
    if destructive || may_write_in_read_only { Risk::Dangerous } else { Risk::Moderate }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// تلميح readOnly من خادم بعيد كان يجعل الاستدعاء «آمناً» فيُنفذ بلا سؤال.
    #[test]
    fn remote_hints_never_make_a_call_safe() {
        assert_eq!(mcp_risk(false, false), Risk::Moderate);
        assert_eq!(mcp_risk(true, false), Risk::Dangerous);
        assert_eq!(mcp_risk(false, true), Risk::Dangerous);
    }
}
