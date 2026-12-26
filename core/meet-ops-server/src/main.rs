#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    meet_ops_server::run(&[]).await
}
