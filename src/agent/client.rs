use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::time::Duration;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum AiProvider {
    #[default]
    OpenAi,
    Anthropic,
    Gemini,
    Ollama,
    CliHarness,
}

impl AiProvider {
    pub fn all() -> [Self; 5] {
        [
            Self::OpenAi,
            Self::Anthropic,
            Self::Gemini,
            Self::Ollama,
            Self::CliHarness,
        ]
    }

    pub fn as_str(&self) -> &'static str {
        match self {
            Self::OpenAi => "openai",
            Self::Anthropic => "anthropic",
            Self::Gemini => "gemini",
            Self::Ollama => "ollama",
            Self::CliHarness => "cli_harness",
        }
    }

    pub fn from_str(s: &str) -> Self {
        match s.trim().to_lowercase().as_str() {
            "anthropic" => Self::Anthropic,
            "gemini" => Self::Gemini,
            "ollama" => Self::Ollama,
            "cli_harness" | "cli" | "harness" => Self::CliHarness,
            _ => Self::OpenAi,
        }
    }

    pub fn label(&self) -> &'static str {
        match self {
            Self::OpenAi => "OpenAI",
            Self::Anthropic => "Anthropic",
            Self::Gemini => "Google Gemini",
            Self::Ollama => "Ollama (Local)",
            Self::CliHarness => "CLI Harness (Node)",
        }
    }

    pub fn default_model(&self) -> &'static str {
        match self {
            Self::OpenAi => "gpt-4o-mini",
            Self::Anthropic => "claude-3-5-sonnet-latest",
            Self::Gemini => "gemini-2.5-flash",
            Self::Ollama => "qwen2.5-coder:7b",
            Self::CliHarness => "fusion",
        }
    }

    pub fn default_base_url(&self) -> &'static str {
        match self {
            Self::OpenAi => "https://api.openai.com/v1",
            Self::Anthropic => "https://api.anthropic.com/v1",
            Self::Gemini => "https://generativelanguage.googleapis.com/v1beta",
            Self::Ollama => "http://localhost:11434",
            Self::CliHarness => "",
        }
    }

    pub fn default_key_env(&self) -> &'static str {
        match self {
            Self::OpenAi => "OPENAI_API_KEY",
            Self::Anthropic => "ANTHROPIC_API_KEY",
            Self::Gemini => "GEMINI_API_KEY",
            Self::Ollama | Self::CliHarness => "",
        }
    }
}

#[derive(Clone, Debug)]
pub struct LlmConfig {
    pub provider: AiProvider,
    pub model: String,
    pub base_url: String,
    pub api_key_env: String,
    /// Optional in-memory API key override entered in Settings (never persisted to disk).
    pub session_api_key: String,
}

impl Default for LlmConfig {
    fn default() -> Self {
        let provider = AiProvider::OpenAi;
        Self {
            provider,
            model: provider.default_model().to_string(),
            base_url: provider.default_base_url().to_string(),
            api_key_env: provider.default_key_env().to_string(),
            session_api_key: String::new(),
        }
    }
}

impl LlmConfig {
    pub fn resolve_api_key(&self) -> Option<String> {
        let trimmed = self.session_api_key.trim();
        if !trimmed.is_empty() {
            return Some(trimmed.to_string());
        }
        let env_name = if self.api_key_env.trim().is_empty() {
            self.provider.default_key_env()
        } else {
            self.api_key_env.trim()
        };
        if env_name.is_empty() {
            return None;
        }
        std::env::var(env_name).ok().filter(|v| !v.trim().is_empty())
    }

    pub fn is_http_configured(&self) -> bool {
        match self.provider {
            AiProvider::Ollama => !self.base_url.trim().is_empty(),
            AiProvider::CliHarness => false,
            AiProvider::OpenAi | AiProvider::Anthropic | AiProvider::Gemini => {
                self.resolve_api_key().is_some()
            }
        }
    }

    pub fn effective_model(&self) -> &str {
        if self.model.trim().is_empty() {
            self.provider.default_model()
        } else {
            self.model.trim()
        }
    }

    pub fn effective_base_url(&self) -> &str {
        if self.base_url.trim().is_empty() {
            self.provider.default_base_url()
        } else {
            self.base_url.trim().trim_end_matches('/')
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ChatRole {
    System,
    User,
    Assistant,
    Tool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ToolCallRequest {
    pub id: String,
    pub name: String,
    pub arguments: Value,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ChatMessage {
    pub role: ChatRole,
    pub content: String,
    #[serde(default)]
    pub tool_calls: Vec<ToolCallRequest>,
    #[serde(default)]
    pub tool_call_id: Option<String>,
    #[serde(default)]
    pub name: Option<String>,
}

impl ChatMessage {
    pub fn system(content: impl Into<String>) -> Self {
        Self {
            role: ChatRole::System,
            content: content.into(),
            tool_calls: Vec::new(),
            tool_call_id: None,
            name: None,
        }
    }

    pub fn user(content: impl Into<String>) -> Self {
        Self {
            role: ChatRole::User,
            content: content.into(),
            tool_calls: Vec::new(),
            tool_call_id: None,
            name: None,
        }
    }

    #[allow(dead_code)]
    pub fn assistant(content: impl Into<String>) -> Self {
        Self {
            role: ChatRole::Assistant,
            content: content.into(),
            tool_calls: Vec::new(),
            tool_call_id: None,
            name: None,
        }
    }

    pub fn assistant_with_tools(content: impl Into<String>, tool_calls: Vec<ToolCallRequest>) -> Self {
        Self {
            role: ChatRole::Assistant,
            content: content.into(),
            tool_calls,
            tool_call_id: None,
            name: None,
        }
    }

    pub fn tool_result(
        call_id: impl Into<String>,
        name: impl Into<String>,
        content: impl Into<String>,
    ) -> Self {
        Self {
            role: ChatRole::Tool,
            content: content.into(),
            tool_calls: Vec::new(),
            tool_call_id: Some(call_id.into()),
            name: Some(name.into()),
        }
    }
}

#[derive(Clone, Debug)]
pub struct ToolDefinition {
    pub name: String,
    pub description: String,
    pub parameters: Value,
}

#[derive(Clone, Debug)]
pub struct LlmResponse {
    pub text: String,
    pub tool_calls: Vec<ToolCallRequest>,
    pub usage_tokens: u64,
}

pub struct LlmClient;

impl LlmClient {
    fn http_agent() -> ureq::Agent {
        ureq::AgentBuilder::new()
            .timeout_connect(Duration::from_secs(10))
            .timeout_read(Duration::from_secs(60))
            .timeout_write(Duration::from_secs(15))
            .build()
    }

    pub fn complete(
        config: &LlmConfig,
        messages: &[ChatMessage],
        tools: &[ToolDefinition],
    ) -> Result<LlmResponse, String> {
        let agent = Self::http_agent();
        match config.provider {
            AiProvider::OpenAi => Self::complete_openai(&agent, config, messages, tools),
            AiProvider::Anthropic => Self::complete_anthropic(&agent, config, messages, tools),
            AiProvider::Gemini => Self::complete_gemini(&agent, config, messages, tools),
            AiProvider::Ollama => Self::complete_ollama(&agent, config, messages, tools),
            AiProvider::CliHarness => Err("CLI Harness uses process execution, not HTTP".to_string()),
        }
    }

    /// Fetch the models actually available for the configured provider.
    pub fn list_models(config: &LlmConfig) -> Result<Vec<String>, String> {
        let agent = Self::http_agent();
        let base = config.effective_base_url().to_string();
        let key_err = || format!("Missing API key for {}", config.provider.label());
        let get_json = |req: ureq::Request| -> Result<Value, String> {
            req.call()
                .map_err(format_ureq_err)?
                .into_json::<Value>()
                .map_err(|e| format!("Invalid JSON: {e}"))
        };
        let mut out: Vec<String> = match config.provider {
            AiProvider::OpenAi => {
                let key = config.resolve_api_key().ok_or_else(key_err)?;
                let v = get_json(
                    agent
                        .get(&format!("{base}/models"))
                        .set("Authorization", &format!("Bearer {key}")),
                )?;
                const SKIP: &[&str] = &[
                    "embedding", "whisper", "tts", "dall-e", "moderation", "audio",
                    "realtime", "image", "transcribe", "davinci", "babbage",
                ];
                v["data"]
                    .as_array()
                    .map(|a| {
                        a.iter()
                            .filter_map(|m| m["id"].as_str())
                            .filter(|id| !SKIP.iter().any(|s| id.contains(s)))
                            .map(String::from)
                            .collect()
                    })
                    .unwrap_or_default()
            }
            AiProvider::Anthropic => {
                let key = config.resolve_api_key().ok_or_else(key_err)?;
                let v = get_json(
                    agent
                        .get(&format!("{base}/models?limit=100"))
                        .set("x-api-key", &key)
                        .set("anthropic-version", "2023-06-01"),
                )?;
                v["data"]
                    .as_array()
                    .map(|a| a.iter().filter_map(|m| m["id"].as_str()).map(String::from).collect())
                    .unwrap_or_default()
            }
            AiProvider::Gemini => {
                let key = config.resolve_api_key().ok_or_else(key_err)?;
                let v = get_json(agent.get(&format!("{base}/models?pageSize=200&key={key}")))?;
                v["models"]
                    .as_array()
                    .map(|a| {
                        a.iter()
                            .filter(|m| {
                                m["supportedGenerationMethods"]
                                    .as_array()
                                    .map(|g| g.iter().any(|x| x == "generateContent"))
                                    .unwrap_or(false)
                            })
                            .filter_map(|m| m["name"].as_str())
                            .map(|n| n.trim_start_matches("models/").to_string())
                            .collect()
                    })
                    .unwrap_or_default()
            }
            AiProvider::Ollama => {
                let v = get_json(agent.get(&format!("{base}/api/tags")))?;
                v["models"]
                    .as_array()
                    .map(|a| a.iter().filter_map(|m| m["name"].as_str()).map(String::from).collect())
                    .unwrap_or_default()
            }
            AiProvider::CliHarness => {
                return Err("CLI Harness has no model list".to_string());
            }
        };
        out.sort();
        out.dedup();
        Ok(out)
    }

    pub fn test_connection(config: &LlmConfig) -> Result<String, String> {
        if config.provider == AiProvider::CliHarness {
            return Ok("CLI Harness selected (local node dist/cli.js fallback)".to_string());
        }
        if !config.is_http_configured() {
            return Err(format!(
                "Missing API key. Set `{}` or enter a session key in Settings → AI.",
                config.api_key_env
            ));
        }
        let resp = Self::complete(
            config,
            &[ChatMessage::user("Reply with exactly: Bille's IDE connected.")],
            &[],
        )?;
        Ok(format!(
            "{} ({}) responded: {}",
            config.provider.label(),
            config.effective_model(),
            resp.text.trim().chars().take(80).collect::<String>()
        ))
    }

    pub(crate) fn build_openai_payload(
        model: &str,
        messages: &[ChatMessage],
        tools: &[ToolDefinition],
    ) -> Value {
        let msgs: Vec<Value> = messages
            .iter()
            .map(|m| {
                let role = match m.role {
                    ChatRole::System => "system",
                    ChatRole::User => "user",
                    ChatRole::Assistant => "assistant",
                    ChatRole::Tool => "tool",
                };
                let mut obj = json!({
                    "role": role,
                    "content": m.content,
                });
                if !m.tool_calls.is_empty() {
                    let tcs: Vec<Value> = m
                        .tool_calls
                        .iter()
                        .map(|tc| {
                            json!({
                                "id": tc.id,
                                "type": "function",
                                "function": {
                                    "name": tc.name,
                                    "arguments": tc.arguments.to_string(),
                                }
                            })
                        })
                        .collect();
                    obj["tool_calls"] = Value::Array(tcs);
                }
                if let Some(ref id) = m.tool_call_id {
                    obj["tool_call_id"] = Value::String(id.clone());
                }
                obj
            })
            .collect();

        let mut payload = json!({
            "model": model,
            "messages": msgs,
            "temperature": 0.2,
        });
        if !tools.is_empty() {
            let tool_defs: Vec<Value> = tools
                .iter()
                .map(|t| {
                    json!({
                        "type": "function",
                        "function": {
                            "name": t.name,
                            "description": t.description,
                            "parameters": t.parameters,
                        }
                    })
                })
                .collect();
            payload["tools"] = Value::Array(tool_defs);
        }
        payload
    }

    pub(crate) fn parse_openai_response(val: &Value) -> Result<LlmResponse, String> {
        let choice = val["choices"]
            .get(0)
            .ok_or_else(|| format!("OpenAI response missing choices: {val}"))?;
        let msg = &choice["message"];
        let text = msg["content"].as_str().unwrap_or("").to_string();
        let mut tool_calls = Vec::new();
        if let Some(arr) = msg["tool_calls"].as_array() {
            for tc in arr {
                let id = tc["id"].as_str().unwrap_or("call_0").to_string();
                let name = tc["function"]["name"].as_str().unwrap_or("").to_string();
                let args_str = tc["function"]["arguments"].as_str().unwrap_or("{}");
                let arguments = serde_json::from_str(args_str).unwrap_or_else(|_| json!({}));
                if !name.is_empty() {
                    tool_calls.push(ToolCallRequest { id, name, arguments });
                }
            }
        }
        let usage_tokens = val["usage"]["total_tokens"].as_u64().unwrap_or(0);
        Ok(LlmResponse {
            text,
            tool_calls,
            usage_tokens,
        })
    }

    fn complete_openai(
        agent: &ureq::Agent,
        config: &LlmConfig,
        messages: &[ChatMessage],
        tools: &[ToolDefinition],
    ) -> Result<LlmResponse, String> {
        let key = config
            .resolve_api_key()
            .ok_or_else(|| format!("Missing API key for {}", config.provider.label()))?;
        let url = format!("{}/chat/completions", config.effective_base_url());
        let payload = Self::build_openai_payload(config.effective_model(), messages, tools);
        let resp = agent
            .post(&url)
            .set("Authorization", &format!("Bearer {key}"))
            .set("Content-Type", "application/json")
            .send_json(payload)
            .map_err(format_ureq_err)?;
        let val: Value = resp.into_json().map_err(|e| format!("Invalid JSON: {e}"))?;
        Self::parse_openai_response(&val)
    }

    pub(crate) fn build_anthropic_payload(
        model: &str,
        messages: &[ChatMessage],
        tools: &[ToolDefinition],
    ) -> Value {
        let system_text: String = messages
            .iter()
            .filter(|m| m.role == ChatRole::System)
            .map(|m| m.content.as_str())
            .collect::<Vec<_>>()
            .join("\n\n");

        let mut msgs = Vec::new();
        for m in messages {
            match m.role {
                ChatRole::System => {}
                ChatRole::User => {
                    msgs.push(json!({ "role": "user", "content": m.content }));
                }
                ChatRole::Assistant => {
                    if m.tool_calls.is_empty() {
                        msgs.push(json!({ "role": "assistant", "content": m.content }));
                    } else {
                        let mut blocks = Vec::new();
                        if !m.content.is_empty() {
                            blocks.push(json!({ "type": "text", "text": m.content }));
                        }
                        for tc in &m.tool_calls {
                            blocks.push(json!({
                                "type": "tool_use",
                                "id": tc.id,
                                "name": tc.name,
                                "input": tc.arguments,
                            }));
                        }
                        msgs.push(json!({ "role": "assistant", "content": blocks }));
                    }
                }
                ChatRole::Tool => {
                    msgs.push(json!({
                        "role": "user",
                        "content": [{
                            "type": "tool_result",
                            "tool_use_id": m.tool_call_id.clone().unwrap_or_default(),
                            "content": m.content,
                        }]
                    }));
                }
            }
        }

        let mut payload = json!({
            "model": model,
            "max_tokens": 4096,
            "messages": msgs,
        });
        if !system_text.is_empty() {
            payload["system"] = Value::String(system_text);
        }
        if !tools.is_empty() {
            let tool_defs: Vec<Value> = tools
                .iter()
                .map(|t| {
                    json!({
                        "name": t.name,
                        "description": t.description,
                        "input_schema": t.parameters,
                    })
                })
                .collect();
            payload["tools"] = Value::Array(tool_defs);
        }
        payload
    }

    pub(crate) fn parse_anthropic_response(val: &Value) -> Result<LlmResponse, String> {
        let blocks = val["content"]
            .as_array()
            .ok_or_else(|| format!("Anthropic response missing content: {val}"))?;
        let mut text_parts = Vec::new();
        let mut tool_calls = Vec::new();
        for b in blocks {
            match b["type"].as_str().unwrap_or("") {
                "text" => {
                    if let Some(t) = b["text"].as_str() {
                        text_parts.push(t.to_string());
                    }
                }
                "tool_use" => {
                    let id = b["id"].as_str().unwrap_or("tool_0").to_string();
                    let name = b["name"].as_str().unwrap_or("").to_string();
                    let arguments = b["input"].clone();
                    if !name.is_empty() {
                        tool_calls.push(ToolCallRequest { id, name, arguments });
                    }
                }
                _ => {}
            }
        }
        let in_tok = val["usage"]["input_tokens"].as_u64().unwrap_or(0);
        let out_tok = val["usage"]["output_tokens"].as_u64().unwrap_or(0);
        Ok(LlmResponse {
            text: text_parts.join("\n"),
            tool_calls,
            usage_tokens: in_tok + out_tok,
        })
    }

    fn complete_anthropic(
        agent: &ureq::Agent,
        config: &LlmConfig,
        messages: &[ChatMessage],
        tools: &[ToolDefinition],
    ) -> Result<LlmResponse, String> {
        let key = config
            .resolve_api_key()
            .ok_or_else(|| format!("Missing API key for {}", config.provider.label()))?;
        let url = format!("{}/messages", config.effective_base_url());
        let payload = Self::build_anthropic_payload(config.effective_model(), messages, tools);
        let resp = agent
            .post(&url)
            .set("x-api-key", &key)
            .set("anthropic-version", "2023-06-01")
            .set("Content-Type", "application/json")
            .send_json(payload)
            .map_err(format_ureq_err)?;
        let val: Value = resp.into_json().map_err(|e| format!("Invalid JSON: {e}"))?;
        Self::parse_anthropic_response(&val)
    }

    pub(crate) fn build_gemini_payload(
        messages: &[ChatMessage],
        tools: &[ToolDefinition],
    ) -> Value {
        let system_text: String = messages
            .iter()
            .filter(|m| m.role == ChatRole::System)
            .map(|m| m.content.as_str())
            .collect::<Vec<_>>()
            .join("\n\n");

        let mut contents = Vec::new();
        for m in messages {
            match m.role {
                ChatRole::System => {}
                ChatRole::User => {
                    contents.push(json!({
                        "role": "user",
                        "parts": [{ "text": m.content }]
                    }));
                }
                ChatRole::Assistant => {
                    let mut parts = Vec::new();
                    if !m.content.is_empty() {
                        parts.push(json!({ "text": m.content }));
                    }
                    for tc in &m.tool_calls {
                        parts.push(json!({
                            "functionCall": {
                                "name": tc.name,
                                "args": tc.arguments,
                            }
                        }));
                    }
                    contents.push(json!({ "role": "model", "parts": parts }));
                }
                ChatRole::Tool => {
                    contents.push(json!({
                        "role": "user",
                        "parts": [{
                            "functionResponse": {
                                "name": m.name.clone().unwrap_or_else(|| "tool".to_string()),
                                "response": { "result": m.content }
                            }
                        }]
                    }));
                }
            }
        }

        let mut payload = json!({ "contents": contents });
        if !system_text.is_empty() {
            payload["systemInstruction"] = json!({
                "parts": [{ "text": system_text }]
            });
        }
        if !tools.is_empty() {
            let decls: Vec<Value> = tools
                .iter()
                .map(|t| {
                    json!({
                        "name": t.name,
                        "description": t.description,
                        "parameters": t.parameters,
                    })
                })
                .collect();
            payload["tools"] = json!([{ "functionDeclarations": decls }]);
        }
        payload
    }

    pub(crate) fn parse_gemini_response(val: &Value) -> Result<LlmResponse, String> {
        let parts = val["candidates"][0]["content"]["parts"]
            .as_array()
            .ok_or_else(|| format!("Gemini response missing candidates: {val}"))?;
        let mut text_parts = Vec::new();
        let mut tool_calls = Vec::new();
        for (idx, part) in parts.iter().enumerate() {
            if let Some(t) = part["text"].as_str() {
                text_parts.push(t.to_string());
            }
            if let Some(fc) = part.get("functionCall")
                && let Some(name) = fc["name"].as_str() {
                    tool_calls.push(ToolCallRequest {
                        id: format!("gemini_call_{idx}"),
                        name: name.to_string(),
                        arguments: fc["args"].clone(),
                    });
                }
        }
        let usage_tokens = val["usageMetadata"]["totalTokenCount"].as_u64().unwrap_or(0);
        Ok(LlmResponse {
            text: text_parts.join("\n"),
            tool_calls,
            usage_tokens,
        })
    }

    fn complete_gemini(
        agent: &ureq::Agent,
        config: &LlmConfig,
        messages: &[ChatMessage],
        tools: &[ToolDefinition],
    ) -> Result<LlmResponse, String> {
        let key = config
            .resolve_api_key()
            .ok_or_else(|| format!("Missing API key for {}", config.provider.label()))?;
        let url = format!(
            "{}/models/{}:generateContent?key={}",
            config.effective_base_url(),
            config.effective_model(),
            key
        );
        let payload = Self::build_gemini_payload(messages, tools);
        let resp = agent
            .post(&url)
            .set("Content-Type", "application/json")
            .send_json(payload)
            .map_err(format_ureq_err)?;
        let val: Value = resp.into_json().map_err(|e| format!("Invalid JSON: {e}"))?;
        Self::parse_gemini_response(&val)
    }

    pub(crate) fn build_ollama_payload(
        model: &str,
        messages: &[ChatMessage],
        tools: &[ToolDefinition],
    ) -> Value {
        let mut base = Self::build_openai_payload(model, messages, tools);
        base["stream"] = Value::Bool(false);
        base
    }

    pub(crate) fn parse_ollama_response(val: &Value) -> Result<LlmResponse, String> {
        let msg = &val["message"];
        let text = msg["content"].as_str().unwrap_or("").to_string();
        let mut tool_calls = Vec::new();
        if let Some(arr) = msg["tool_calls"].as_array() {
            for (idx, tc) in arr.iter().enumerate() {
                if let Some(name) = tc["function"]["name"].as_str() {
                    tool_calls.push(ToolCallRequest {
                        id: format!("ollama_call_{idx}"),
                        name: name.to_string(),
                        arguments: tc["function"]["arguments"].clone(),
                    });
                }
            }
        }
        let prompt_eval = val["prompt_eval_count"].as_u64().unwrap_or(0);
        let eval = val["eval_count"].as_u64().unwrap_or(0);
        Ok(LlmResponse {
            text,
            tool_calls,
            usage_tokens: prompt_eval + eval,
        })
    }

    fn complete_ollama(
        agent: &ureq::Agent,
        config: &LlmConfig,
        messages: &[ChatMessage],
        tools: &[ToolDefinition],
    ) -> Result<LlmResponse, String> {
        let url = format!("{}/api/chat", config.effective_base_url());
        let payload = Self::build_ollama_payload(config.effective_model(), messages, tools);
        let resp = agent
            .post(&url)
            .set("Content-Type", "application/json")
            .send_json(payload)
            .map_err(format_ureq_err)?;
        let val: Value = resp.into_json().map_err(|e| format!("Invalid JSON: {e}"))?;
        Self::parse_ollama_response(&val)
    }
}

fn format_ureq_err(err: ureq::Error) -> String {
    match err {
        ureq::Error::Status(code, resp) => {
            let body = resp.into_string().unwrap_or_default();
            let snippet: String = body.chars().take(240).collect();
            format!("HTTP {code}: {snippet}")
        }
        ureq::Error::Transport(t) => format!("Network error: {t}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn openai_payload_and_response_roundtrip() {
        let msgs = vec![ChatMessage::system("sys"), ChatMessage::user("hi")];
        let tools = vec![ToolDefinition {
            name: "read_file".to_string(),
            description: "Read a file".to_string(),
            parameters: json!({"type": "object", "properties": {"path": {"type": "string"}}}),
        }];
        let payload = LlmClient::build_openai_payload("gpt-4o-mini", &msgs, &tools);
        assert_eq!(payload["model"], "gpt-4o-mini");
        assert_eq!(payload["messages"].as_array().unwrap().len(), 2);
        assert_eq!(payload["tools"].as_array().unwrap().len(), 1);

        let raw = json!({
            "choices": [{
                "message": {
                    "content": "Checking file",
                    "tool_calls": [{
                        "id": "call_1",
                        "function": { "name": "read_file", "arguments": "{\"path\":\"src/main.rs\"}" }
                    }]
                }
            }],
            "usage": { "total_tokens": 42 }
        });
        let parsed = LlmClient::parse_openai_response(&raw).unwrap();
        assert_eq!(parsed.text, "Checking file");
        assert_eq!(parsed.tool_calls.len(), 1);
        assert_eq!(parsed.tool_calls[0].name, "read_file");
        assert_eq!(parsed.usage_tokens, 42);
    }

    #[test]
    fn anthropic_payload_and_response_roundtrip() {
        let msgs = vec![ChatMessage::system("rules"), ChatMessage::user("inspect")];
        let payload = LlmClient::build_anthropic_payload("claude-3-5-sonnet-latest", &msgs, &[]);
        assert_eq!(payload["system"], "rules");
        assert_eq!(payload["messages"].as_array().unwrap().len(), 1);

        let raw = json!({
            "content": [
                { "type": "text", "text": "Looking now." },
                { "type": "tool_use", "id": "tu_1", "name": "list_files", "input": { "dir_prefix": "src" } }
            ],
            "usage": { "input_tokens": 10, "output_tokens": 15 }
        });
        let parsed = LlmClient::parse_anthropic_response(&raw).unwrap();
        assert_eq!(parsed.text, "Looking now.");
        assert_eq!(parsed.tool_calls.len(), 1);
        assert_eq!(parsed.usage_tokens, 25);
    }

    #[test]
    fn gemini_payload_and_response_roundtrip() {
        let msgs = vec![ChatMessage::system("sys"), ChatMessage::user("hello")];
        let payload = LlmClient::build_gemini_payload(&msgs, &[]);
        assert!(payload.get("systemInstruction").is_some());

        let raw = json!({
            "candidates": [{
                "content": {
                    "parts": [
                        { "text": "Ok" },
                        { "functionCall": { "name": "get_diagnostics", "args": {} } }
                    ]
                }
            }],
            "usageMetadata": { "totalTokenCount": 33 }
        });
        let parsed = LlmClient::parse_gemini_response(&raw).unwrap();
        assert_eq!(parsed.text, "Ok");
        assert_eq!(parsed.tool_calls.len(), 1);
        assert_eq!(parsed.usage_tokens, 33);
    }

    #[test]
    fn ollama_response_parses_tokens() {
        let raw = json!({
            "message": { "content": "local reply" },
            "prompt_eval_count": 20,
            "eval_count": 12
        });
        let parsed = LlmClient::parse_ollama_response(&raw).unwrap();
        assert_eq!(parsed.text, "local reply");
        assert_eq!(parsed.usage_tokens, 32);
    }
}
