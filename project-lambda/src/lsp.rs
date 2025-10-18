use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::process::{Child, ChildStdin, ChildStdout, Command};
use tokio::sync::mpsc;
use tokio::runtime::Handle;

/// The main client struct
#[derive(Clone)]
pub struct LspClient {
    // We will use this to send messages *to* the LSP
    to_server: mpsc::Sender<String>,
}

impl LspClient {
    /// Spawns the pyright language server and starts the client
    pub fn new(rt: &Handle) -> Self {
        let (to_server_tx, mut to_server_rx) = mpsc::channel::<String>(10);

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

            // 3. Start the "read" task (on the current task)
            // This task reads from the LSP's stdout
            let mut reader = BufReader::new(stdout);
            let mut buffer = String::new();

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

                    // For now, just print the message from the server
                    println!("LSP Message: {}", body);

                    // TODO: Deserialize and handle the message on the GTK thread
                    // glib::MainContext::default().spawn_local( ... );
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