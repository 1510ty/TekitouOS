use crate::shell::command::CommandResult;

pub fn execute(args: &[&str]) -> CommandResult {
    if args.len() > 1 {
        crate::println!("使い方: ls [パス]");
        return CommandResult::Continue;
    }

    match args.first() {
        Some(path) => {
            crate::println!(
                "ls: ファイルシステムサポートはまだ実装されていません、しばしお待ちを (path: {})",
                path
            );
        }

        None => {
            crate::println!(
                "ls: ファイルシステムはまだ実装されていません、しばしお待ちを"
            );
        }
    }

    CommandResult::Continue
}