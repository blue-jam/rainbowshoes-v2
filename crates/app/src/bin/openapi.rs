//! Prints the OpenAPI document. The web client is generated from it.

use std::io::Write;

use rainbowshoes_app::http;

fn main() -> anyhow::Result<()> {
    let json = http::openapi().to_pretty_json()?;
    writeln!(std::io::stdout(), "{json}")?;
    Ok(())
}
