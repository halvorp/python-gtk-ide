use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader, AsyncReadExt};
use tokio::process::Command;
use tokio::sync::mpsc;
use tokio::runtime::Handle;
use crate::lsp_types;

/// The main client struct
#[derive(Clone)]
pub struct LspClient {
    // We will use this to send messages *to* the LSP
    to_server: mpsc::Sender<String>,
}

impl LspClient {
    /// Spawns the pyright language server and starts the client
    pub fn new(rt: &Handle, diag_sender: mpsc::Sender<lsp_types::PublishDiagnosticsParams>, comp_sender: mpsc::Sender<Vec<lsp_types::CompletionItem>>) -> Self {
        let (to_server_tx, mut to_server_rx) = mpsc::channel::<String>(10);

        let init_tx = to_server_tx.clone();

        // Spawn the main task onto the tokio runtime
        rt.spawn(async move {
            // 1. Spawn the pyright process
            let mut child = Command::new("pyright-langserver")
                .arg("--stdio")
                .stdin(std::process::Stdio::piped())
                .stdout(std::process::Stdio::piped())
                .stderr(std::process::Stdio::null()) // You can pipe this too for logging
                .spawn()
                .expect("Failed to spawn pyright-langserver. Is it in your PATH?");

            let mut stdin = child.stdin.take().expect("Failed to get stdin");
            let stdout = child.stdout.take().expect("Failed to get stdout");

            // 2. Start the "write" task
            // This task listens on the channel and writes messages to the LSP's stdin
            tokio::spawn(async move {
                while let Some(message) = to_server_rx.recv().await {
                    // LSP messages need a Content-Length header
                    let msg_len = message.len();
                    let header = format!("Content-Length: {}\r\n\r\n", msg_len);

                    stdin.write_all(header.as_bytes()).await.unwrap();
                    stdin.write_all(message.as_bytes()).await.unwrap();
                }
            });

            // --- SEND INITIALIZE MESSAGE ---
            let root_dir = std::env::current_dir().unwrap();
            let root_uri = format!("file://{}", root_dir.to_string_lossy());

            let init_payload = serde_json::json!({
                "jsonrpc": "2.0",
                "id": 1,
                "method": "initialize",
                "params": {
                    "processId": std::process::id(),
                    "rootUri": root_uri,
                    "capabilities": {}
                }
            });

            init_tx.send(init_payload.to_string()).await.expect("Failed to send initialize");

            // 3. Start the "read" task (on the current task)
            // This task reads from the LSP's stdout
            let mut reader = BufReader::new(stdout);
            loop {
                let mut content_length = 0;
                let mut line_buffer = String::new();

                // Read headers
                loop {
                    line_buffer.clear();
                    if reader.read_line(&mut line_buffer).await.unwrap_or(0) == 0 {
                        eprintln!("LSP server closed connection.");
                        return;
                    }
                    if line_buffer.trim().is_empty() {
                        // End of headers
                        break;
                    }
                    if let Some(len_str) = line_buffer.strip_prefix("Content-Length: ") {
                        content_length = len_str.trim().parse().unwrap_or(0);
                    }
                }

                if content_length > 0 {
                    let mut body_buffer = vec![0; content_length];
                    reader.read_exact(&mut body_buffer).await.unwrap();
                    let body = String::from_utf8(body_buffer).unwrap();

                    let value: serde_json::Value = serde_json::from_str(&body).unwrap();

                    if let Some(method) = value.get("method") {
                        if method == "textDocument/publishDiagnostics" {
                            if let Ok(params) = serde_json::from_value(value["params"].clone()) {
                                diag_sender.send(params).await.unwrap();
                            }
                        }
                    } else if let Some(id) = value.get("id") {
                        // Assume ID 2 is for completions (a real app would track IDs)
                        if id.as_i64() == Some(2) {
                            if let Ok(result) = serde_json::from_value(value["result"].clone()) {
                                comp_sender.send(result).await.unwrap();
                            }
                        }
                    }
                }
            }
        });

        Self { to_server: to_server_tx }
    }

    /// Sends a message to the LSP server
    pub fn send_message(&self, message_json: String) {
        // We use `try_send` to avoid blocking in a sync context
        // This is a simplification; a real implementation might
        // want to `spawn_blocking` or make this async.
        if let Err(e) = self.to_server.try_send(message_json) {
            eprintln!("Failed to send message to LSP: {}", e);
        }
    }
}