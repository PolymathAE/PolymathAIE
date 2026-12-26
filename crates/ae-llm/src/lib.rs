#![forbid(unsafe_code)]
//! Optional LLM backends. The default engine stays extractive.

use ae_types::{GenParams, LlmBackend, LlmError, ModelInfo, Prompt, TokenSink};
use async_trait::async_trait;
use serde_json::json;

/// HTTP backend for a user-run Ollama server.
#[derive(Debug, Clone)]
pub struct OllamaBackend {
    endpoint: String,
    model: String,
    client: reqwest::Client,
}

impl OllamaBackend {
    /// Creates a backend for `endpoint` and `model`.
    pub fn new(endpoint: impl Into<String>, model: impl Into<String>) -> Result<Self, LlmError> {
        let client = reqwest::Client::builder()
            .timeout(std::time::Duration::from_secs(60))
            .build()
            .map_err(|e| LlmError::Network(e.to_string()))?;
        Ok(Self {
            endpoint: endpoint.into().trim_end_matches('/').to_string(),
            model: model.into(),
            client,
        })
    }

    /// Reads `AE_OLLAMA_URL` and `AE_OLLAMA_MODEL`, with local defaults.
    pub fn from_env() -> Result<Self, LlmError> {
        let endpoint =
            std::env::var("AE_OLLAMA_URL").unwrap_or_else(|_| "http://127.0.0.1:11434".to_string());
        let model = std::env::var("AE_OLLAMA_MODEL").unwrap_or_else(|_| "llama3.2".to_string());
        Self::new(endpoint, model)
    }
}

#[async_trait]
impl LlmBackend for OllamaBackend {
    async fn generate(
        &self,
        prompt: &Prompt,
        params: &GenParams,
        out: &mut dyn TokenSink,
    ) -> Result<(), LlmError> {
        let url = format!("{}/api/generate", self.endpoint);
        let body = json!({
            "model": self.model,
            "system": prompt.system,
            "prompt": prompt.user,
            "stream": false,
            "options": { "temperature": params.temperature }
        });
        let resp = self
            .client
            .post(url)
            .json(&body)
            .send()
            .await
            .map_err(|e| LlmError::Network(e.to_string()))?;
        if !resp.status().is_success() {
            return Err(LlmError::Backend(format!(
                "ollama status {}",
                resp.status()
            )));
        }
        let v: serde_json::Value = resp
            .json()
            .await
            .map_err(|e| LlmError::InvalidResponse(e.to_string()))?;
        let text = v
            .get("response")
            .and_then(|x| x.as_str())
            .ok_or_else(|| LlmError::InvalidResponse("missing response".into()))?;
        out.push(text);
        Ok(())
    }

    fn info(&self) -> ModelInfo {
        ModelInfo {
            name: self.model.clone(),
            quantization: None,
            context_length: None,
            approx_ram_mb: None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn records_model_name() {
        let backend = OllamaBackend::new("http://127.0.0.1:11434", "tiny").unwrap();
        assert_eq!(backend.info().name, "tiny");
    }
}
