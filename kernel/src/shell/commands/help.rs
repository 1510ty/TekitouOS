use crate::shell::command::{CommandResult, COMMANDS, find_command};

pub fn execute(args: &[&str]) -> CommandResult {
    if args.len() > 1 {
        crate::println!("使い方: help [command]");
        return CommandResult::Continue;
    }

    if let Some(&name) = args.first() {
        let Some(command) = find_command(name) else {
            crate::println!(
                "help: 未知のコマンド '{}'",
                name
            );

            return CommandResult::Continue;
        };

        if name != command.name {
            crate::println!(
                "'{}' は '{}' のエイリアスです",
                name,
                command.name
            );
        }

        crate::println!(
            "{} - {}",
            command.name,
            command.description
        );

        crate::println!("使用方法: {}", command.usage);

        return CommandResult::Continue;
    }

    crate::println!("存在するコマンド:");

    for command in COMMANDS {
        crate::print!("  {:<10}", command.name);

        if !command.aliases.is_empty() {
            crate::print!(" (別名: ");

            for (i, alias) in command.aliases.iter().enumerate() {
                if i != 0 {
                    crate::print!(", ");
                }

                crate::print!("{}", alias);
            }

            crate::print!(")");
        }

        crate::println!(" {}", command.description);
    }

    CommandResult::Continue
}