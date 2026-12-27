//! ربط الإضافات (خوادم MCP) من الواجهة، وقائمة الأدوات الكاملة للوكيل.

use serde_json::{json, Value};

use super::Runtime;
use crate::providers::ToolDef;

impl Runtime {
    /// أدوات نترون المدمجة + أدوات الإضافات المربوطة.
    pub(crate) async fn all_tools(&self) -> Vec<ToolDef> {
        let mut tools = crate::tools::definitions();
        tools.extend(self.mcp.definitions().await);
        tools
    }

    pub async fn mcp_list(&self) -> Value {
        json!(self.mcp.list().await)
    }

    /// يربط خادماً بعيداً. عند الحاجة يفتح صفحة تسجيل الدخول للخدمة في المتصفح.
    pub async fn mcp_connect(&self, id: &str, name: &str, url: &str, api_key: Option<String>) -> Result<Value, String> {
        let url = url.trim();
        if !crate::mcp::oauth::safe_endpoint(url) {
            return Err("Use an https:// MCP address (or a local http://127.0.0.1 server).".into());
        }
        let server = self.mcp.connect_http(id, name, url, api_key.as_deref(), crate::tools::open_in_browser).await?;
        Ok(json!(server))
    }

    pub async fn mcp_connect_stdio(&self, id: &str, name: &str, command: &str, args: Vec<String>) -> Result<Value, String> {
        Ok(json!(self.mcp.connect_stdio(id, name, command, &args).await?))
    }

    pub async fn mcp_remove(&self, id: &str) {
        self.mcp.remove(id).await;
    }

    pub async fn mcp_refresh(&self, id: &str) -> Result<usize, String> {
        self.mcp.refresh_tools(id).await
    }
}
