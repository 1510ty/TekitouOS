mod parser;
mod command;
mod commands;

pub use parser::{
    parse,
    ParseError,
    ParsedCommand,
};

pub use command::CommandResult;

/// 入力文字列を解析してコマンドを実行する。
pub fn execute(input: &str) -> CommandResult {
    let parsed = match parser::parse(input) {
        Ok(Some(command)) => command,

        Ok(None) => {
            return CommandResult::Continue;
        }

        Err(error) => {
            crate::println!(
                "構文エラー: {:?}",
                error
            );

            return CommandResult::Continue;
        }
    };

    command::dispatch(&parsed)
}