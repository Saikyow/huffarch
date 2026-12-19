mod archive;
mod format;
mod huffman;

use std::env;
use std::path::Path;
use std::process;

fn print_usage(program: &str) {
    eprintln!(
        "huffarch — CLI-архиватор со сжатием по алгоритму Хаффмана

Использование:
  {program} pack <архив.hfa> <файл_или_папка>   Упаковать файл или папку в архив
  {program} unpack <архив.hfa> <выходная_папка> Распаковать архив с восстановлением структуры
  {program} list <архив.hfa>                    Показать содержимое архива

Примеры:
  {program} pack backup.hfa ./my_folder
  {program} list backup.hfa
  {program} unpack backup.hfa ./restored"
    );
}

fn main() {
    let args: Vec<String> = env::args().collect();
    let program = args.first().map(|s| s.as_str()).unwrap_or("huffarch");

    if args.len() < 2 {
        print_usage(program);
        process::exit(1);
    }

    let result = match args[1].as_str() {
        "pack" => {
            if args.len() != 4 {
                print_usage(program);
                process::exit(1);
            }
            archive::pack(Path::new(&args[3]), Path::new(&args[2]))
        }
        "unpack" => {
            if args.len() != 4 {
                print_usage(program);
                process::exit(1);
            }
            archive::unpack(Path::new(&args[2]), Path::new(&args[3]))
        }
        "list" => {
            if args.len() != 3 {
                print_usage(program);
                process::exit(1);
            }
            archive::list(Path::new(&args[2]))
        }
        "-h" | "--help" | "help" => {
            print_usage(program);
            Ok(())
        }
        other => {
            eprintln!("Неизвестная команда: {}", other);
            print_usage(program);
            process::exit(1);
        }
    };

    if let Err(err) = result {
        eprintln!("Ошибка: {}", err);
        process::exit(1);
    }
}
