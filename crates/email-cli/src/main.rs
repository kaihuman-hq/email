use std::process::ExitCode;

#[tokio::main(flavor = "current_thread")]
async fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let code = email_cli::run(&args, &|k| std::env::var(k).ok()).await;
    ExitCode::from(code)
}
