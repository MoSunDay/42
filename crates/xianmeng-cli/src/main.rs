use clap::Parser;
use xianmeng_cli::{execute_cli, CliArgs};

#[tokio::main(flavor = "current_thread")]
async fn main() {
    let args = CliArgs::parse();
    let out = execute_cli(args).await;
    println!("{}", out.to_single_line_json());
    std::process::exit(out.exit_code);
}
