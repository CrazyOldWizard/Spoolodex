//! Cloud vision: send a photo to a chat-completions endpoint and ask for JSON.

use super::{PhotoInput, PhotoRecognizer, RecognizerFuture, Suggestion};
use base64::Engine;
use serde::Deserialize;

const ENDPOINT: &str = "https://api.openai.com/v1/chat/completions";

const PROMPT: &str = "You identify 3D printer filament spools from a photo of \
the spool, its label, or its box. Reply with a single JSON object with exactly \
these keys: brand, material, color_name, color_hex, weight_grams, product_name. \
Use null for anything you cannot read. material must be an uppercase polymer \
code such as PLA, PETG, ABS, ASA or TPU. color_hex must be #rrggbb or null. \
weight_grams must be an integer net filament weight in grams or null. Do not \
guess brand from colour alone.";

pub struct OpenAiVision {
    api_key: String,
    model: String,
    client: reqwest::Client,
}

impl OpenAiVision {
    pub fn new(api_key: String, model: String) -> Self {
        let client = reqwest::Client::builder()
            .timeout(std::time::Duration::from_secs(45))
            .build()
            .unwrap_or_default();

        Self {
            api_key,
            model,
            client,
        }
    }
}

#[derive(Debug, Deserialize)]
struct VisionPayload {
    #[serde(default)]
    brand: Option<String>,
    #[serde(default)]
    material: Option<String>,
    #[serde(default)]
    color_name: Option<String>,
    #[serde(default)]
    color_hex: Option<String>,
    #[serde(default)]
    weight_grams: Option<i64>,
    #[serde(default)]
    product_name: Option<String>,
}

impl PhotoRecognizer for OpenAiVision {
    fn source(&self) -> &'static str {
        "openai"
    }

    fn recognize<'a>(
        &'a self,
        input: PhotoInput,
    ) -> RecognizerFuture<'a, Result<Vec<Suggestion>, String>> {
        Box::pin(async move {
            let encoded = base64::engine::general_purpose::STANDARD.encode(&input.bytes);
            let data_url = format!("data:{};base64,{encoded}", input.mime);

            let body = serde_json::json!({
                "model": self.model,
                "response_format": { "type": "json_object" },
                "max_tokens": 300,
                "messages": [
                    { "role": "system", "content": PROMPT },
                    {
                        "role": "user",
                        "content": [
                            { "type": "text", "text": "Identify this filament spool." },
                            { "type": "image_url", "image_url": { "url": data_url } }
                        ]
                    }
                ]
            });

            let response = self
                .client
                .post(ENDPOINT)
                .bearer_auth(&self.api_key)
                .json(&body)
                .send()
                .await
                .map_err(|error| format!("vision request failed: {error}"))?;

            let status = response.status();
            let text = response
                .text()
                .await
                .map_err(|error| format!("reading vision response: {error}"))?;

            if !status.is_success() {
                // Never echo the API key; the body is the provider's error text.
                return Err(format!("vision provider returned {status}: {text}"));
            }

            let parsed: serde_json::Value = serde_json::from_str(&text)
                .map_err(|error| format!("vision response was not JSON: {error}"))?;

            let content = parsed["choices"][0]["message"]["content"]
                .as_str()
                .ok_or_else(|| "vision response had no message content".to_string())?;

            // The model is asked for a JSON object; tolerate code fences anyway.
            let payload: VisionPayload = serde_json::from_str(strip_fences(content))
                .map_err(|error| format!("vision content was not the expected JSON: {error}"))?;

            let mut suggestion = Suggestion::new("openai");
            suggestion.brand = payload.brand;
            suggestion.material = payload.material;
            suggestion.color_name = payload.color_name;
            suggestion.color_hex = payload.color_hex;
            suggestion.weight_grams = payload.weight_grams;
            suggestion.name = payload.product_name;

            let suggestion = suggestion.clean();
            Ok(if suggestion.is_useful() {
                vec![suggestion]
            } else {
                Vec::new()
            })
        })
    }
}

fn strip_fences(content: &str) -> &str {
    let trimmed = content.trim();
    let without_prefix = trimmed
        .strip_prefix("```json")
        .or_else(|| trimmed.strip_prefix("```"))
        .unwrap_or(trimmed);

    without_prefix
        .strip_suffix("```")
        .unwrap_or(without_prefix)
        .trim()
}

#[cfg(test)]
mod tests {
    use super::strip_fences;

    #[test]
    fn unwraps_code_fences() {
        assert_eq!(strip_fences("```json\n{\"a\":1}\n```"), "{\"a\":1}");
        assert_eq!(strip_fences("{\"a\":1}"), "{\"a\":1}");
        assert_eq!(strip_fences("```\n{\"a\":1}```"), "{\"a\":1}");
    }
}
