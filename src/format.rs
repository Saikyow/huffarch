use std::io::{self, Read, Write};

/// Магические байты заголовка архива (.hfa — Huffman Archive).
pub const MAGIC: &[u8; 8] = b"HUFFARCH";
/// Текущая версия формата.
pub const VERSION: u8 = 1;

/// Тип записи в архиве.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EntryType {
    Directory = 0,
    File = 1,
}

impl EntryType {
    fn from_u8(v: u8) -> io::Result<Self> {
        match v {
            0 => Ok(EntryType::Directory),
            1 => Ok(EntryType::File),
            _ => Err(io::Error::new(
                io::ErrorKind::InvalidData,
                format!("Неизвестный тип записи в архиве: {}", v),
            )),
        }
    }
}

/// Запись внутри архива (файл или директория).
#[derive(Debug)]
pub struct ArchiveEntry {
    pub entry_type: EntryType,
    pub path: String,
    pub original_size: u64,
    pub compressed_size: u64,
    pub compressed_data: Vec<u8>,
}

/// Запись заголовка архива.
pub fn write_header<W: Write>(writer: &mut W, entry_count: u32) -> io::Result<()> {
    writer.write_all(MAGIC)?;
    writer.write_all(&[VERSION])?;
    writer.write_all(&entry_count.to_le_bytes())?;
    Ok(())
}

/// Чтение и проверка заголовка архива.
pub fn read_header<R: Read>(reader: &mut R) -> io::Result<u32> {
    let mut magic = [0u8; 8];
    reader.read_exact(&mut magic)?;
    if &magic != MAGIC {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "Файл не является архивом HUFFARCH (неверная сигнатура)",
        ));
    }

    let mut version = [0u8; 1];
    reader.read_exact(&mut version)?;
    if version[0] != VERSION {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            format!("Неподдерживаемая версия формата архива: {}", version[0]),
        ));
    }

    let mut count_bytes = [0u8; 4];
    reader.read_exact(&mut count_bytes)?;
    Ok(u32::from_le_bytes(count_bytes))
}

/// Запись одной записи (файла или директории) в архив.
pub fn write_entry<W: Write>(writer: &mut W, entry: &ArchiveEntry) -> io::Result<()> {
    writer.write_all(&[entry.entry_type as u8])?;

    let path_bytes = entry.path.as_bytes();
    let path_len = path_bytes.len() as u32;
    writer.write_all(&path_len.to_le_bytes())?;
    writer.write_all(path_bytes)?;

    if entry.entry_type == EntryType::File {
        writer.write_all(&entry.original_size.to_le_bytes())?;
        writer.write_all(&entry.compressed_size.to_le_bytes())?;
        writer.write_all(&entry.compressed_data)?;
    }

    Ok(())
}

/// Чтение одной записи из архива (вместе со сжатыми данными).
pub fn read_entry<R: Read>(reader: &mut R) -> io::Result<ArchiveEntry> {
    let mut type_byte = [0u8; 1];
    reader.read_exact(&mut type_byte)?;
    let entry_type = EntryType::from_u8(type_byte[0])?;

    let mut path_len_bytes = [0u8; 4];
    reader.read_exact(&mut path_len_bytes)?;
    let path_len = u32::from_le_bytes(path_len_bytes) as usize;

    let mut path_bytes = vec![0u8; path_len];
    reader.read_exact(&mut path_bytes)?;
    let path = String::from_utf8(path_bytes).map_err(|e| {
        io::Error::new(
            io::ErrorKind::InvalidData,
            format!("Некорректная UTF-8 кодировка пути: {}", e),
        )
    })?;

    validate_relative_path(&path)?;

    if entry_type == EntryType::Directory {
        return Ok(ArchiveEntry {
            entry_type,
            path,
            original_size: 0,
            compressed_size: 0,
            compressed_data: Vec::new(),
        });
    }

    let mut size_buf = [0u8; 8];
    reader.read_exact(&mut size_buf)?;
    let original_size = u64::from_le_bytes(size_buf);

    reader.read_exact(&mut size_buf)?;
    let compressed_size = u64::from_le_bytes(size_buf);

    let mut compressed_data = vec![0u8; compressed_size as usize];
    reader.read_exact(&mut compressed_data)?;

    Ok(ArchiveEntry {
        entry_type,
        path,
        original_size,
        compressed_size,
        compressed_data,
    })
}

/// Защита от Path Traversal при распаковке архива.
fn validate_relative_path(path: &str) -> io::Result<()> {
    if path.is_empty() || path.starts_with('/') || path.starts_with('\\') {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            format!("Небезопасный абсолютный путь в архиве: {}", path),
        ));
    }

    for part in path.split('/') {
        if part == ".." {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                format!("Обнаружена попытка выхода за пределы каталога ('..'): {}", path),
            ));
        }
    }

    Ok(())
}
