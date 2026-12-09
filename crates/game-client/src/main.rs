fn main() {
    let (name, instruments) = game_client::client_capabilities();
    println!("{name} (procedural instruments: {instruments})");
}
