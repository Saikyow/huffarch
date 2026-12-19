use std::fs::{self, File};
use std::io::{self, BufReader, BufWriter, Write};
use std::path::{Path, PathBuf};

use crate::format::{read_entry, read_header, write_entry, write_header, ArchiveEntry, EntryType};
use crate::huffman;

/// Собирает все файлы и директории рекурсивно относительно корневого пути.

fn collect_paths(root: &Path, current: &Path, out: &mut Vec<(EntryType, PathBuf, String)>) -> io::Result<()> {
    let meta = fs::metadata(current)?;
    let rel_path = current
        .strip_prefix(root)
        .map_err(|e| io::Error::new(io::ErrorKind::Other, e))?;

    // Нормализуем разделители пути в '/' для кроссплатформенности.
    let rel_str = rel_path
        .components()
        .map(|c| c.as_os_str().to_string_lossy().into_owned())
        .collect::<Vec<_>>()
        .join("/");

    if meta.is_dir() {
        if !rel_str.is_empty() {
            out.push((EntryType::Directory, current.to_path_buf(), rel_str));
        }
        let mut children: Vec<PathBuf> = fs::read_dir(current)?
            .map(|res| res.map(|e| e.path()))
            .collect::<io::Result<_>>()?;
        children.sort();
        for child in children {
            collect_paths(root, &child, out)?;
        }
    } else if meta.is_file() {
        let name = if rel_str.is_empty() {
            current
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_else(|| "file".to_string())
        } else {
            rel_str
        };
        out.push((EntryType::File, current.to_path_buf(), name));
    }

    Ok(())
}

/// Упаковка файла или директории в архив `.hfa`.
pub fn pack(input_path: &Path, archive_path: &Path) -> io::Result<()> {
    if !input_path.exists() {
        return Err(io::Error::new(
            io::ErrorKind::NotFound,
            format!("Путь не найден: {}", input_path.display()),
        ));
    }

    let root = if input_path.is_dir() {
        input_path.parent().unwrap_or_else(|| Path::new("."))
    } else {
        input_path
    };

    let mut items = Vec::new();
    collect_paths(root, input_path, &mut items)?;

    let file = File::create(archive_path)?;
    let mut writer = BufWriter::new(file);

    write_header(&mut writer, items.len() as u32)?;

    let mut total_orig: u64 = 0;
    let mut total_comp: u64 = 0;

    for (entry_type, full_path, rel_str) in items {
        match entry_type {
            EntryType::Directory => {
                let entry = ArchiveEntry {
                    entry_type: EntryType::Directory,
                    path: rel_str,
                    original_size: 0,
                    compressed_size: 0,
                    compressed_data: Vec::new(),
                };
                write_entry(&mut writer, &entry)?;
            }
            EntryType::File => {
                let data = fs::read(&full_path)?;
                let original_size = data.len() as u64;
                let compressed_data = huffman::compress(&data);
                let compressed_size = compressed_data.len() as u64;

                total_orig += original_size;
                total_comp += compressed_size;

                let entry = ArchiveEntry {
                    entry_type: EntryType::File,
                    path: rel_str.clone(),
                    original_size,
                    compressed_size,
                    compressed_data,
                };
                write_entry(&mut writer, &entry)?;

                println!(
                    "  [FILE] {} ({} -> {} байт)",
                    rel_str, original_size, compressed_size
                );
            }
        }
    }

    writer.flush()?;

    let ratio = if total_orig > 0 {
        (total_comp as f64 / total_orig as f64) * 100.0
    } else {
        100.0
    };
    println!(
        "Готово! Архив создан: {}\nИсходный размер: {} байт | Сжатый блок: {} байт ({:.1}%)",
        archive_path.display(),
        total_orig,
        total_comp,
        ratio
    );
    Ok(())
}

/// Распаковка архива `.hfa` в указанную директорию.
pub fn unpack(archive_path: &Path, output_dir: &Path) -> io::Result<()> {
    let file = File::open(archive_path)?;
    let mut reader = BufReader::new(file);

    let count = read_header(&mut reader)?;
    fs::create_dir_all(output_dir)?;

    for _ in 0..count {
        let entry = read_entry(&mut reader)?;
        let target_path = output_dir.join(&entry.path);

        match entry.entry_type {
            EntryType::Directory => {
                fs::create_dir_all(&target_path)?;
                println!("  [DIR]  {}", entry.path);
            }
            EntryType::File => {
                if let Some(parent) = target_path.parent() {
                    fs::create_dir_all(parent)?;
                }
                let data = huffman::decompress(&entry.compressed_data)?;
                fs::write(&target_path, data)?;
                println!("  [FILE] {} ({} байт)", entry.path, entry.original_size);
            }
        }
    }

    println!("Распаковка завершена в: {}", output_dir.display());
    Ok(())
}

/// Вывод содержимого архива без распаковки.
pub fn list(archive_path: &Path) -> io::Result<()> {
    let file = File::open(archive_path)?;
    let mut reader = BufReader::new(file);

    let count = read_header(&mut reader)?;
    println!("Архив: {} (записей: {})", archive_path.display(), count);
    println!("{:<6} {:>12} {:>12} {:>7}  {}", "ТИП", "ИСХОДНЫЙ", "СЖАТЫЙ", "КОЭФФ.", "ПУТЬ");
    println!("{}", "-".repeat(65));

    for _ in 0..count {
        let entry = read_entry(&mut reader)?;
        match entry.entry_type {
            EntryType::Directory => {
                println!("{:<6} {:>12} {:>12} {:>7}  {}/", "DIR", "-", "-", "-", entry.path);
            }
            EntryType::File => {
                let ratio = if entry.original_size > 0 {
                    format!("{:.1}%", (entry.compressed_size as f64 / entry.original_size as f64) * 100.0)
                } else {
                    "-".to_string()
                };
                println!(
                    "{:<6} {:>12} {:>12} {:>7}  {}",
                    "FILE", entry.original_size, entry.compressed_size, ratio, entry.path
                );
            }
        }
    }

    Ok(())
}
