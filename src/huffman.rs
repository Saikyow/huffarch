use std::cmp::Ordering;
use std::collections::BinaryHeap;
use std::io;

/// Узел дерева Хаффмана.
#[derive(Debug, Clone)]
enum Node {
    Leaf {
        byte: u8,
        freq: u64,
    },
    Internal {
        freq: u64,
        left: Box<Node>,
        right: Box<Node>,
    },
}

impl Node {
    fn freq(&self) -> u64 {
        match self {
            Node::Leaf { freq, .. } | Node::Internal { freq, .. } => *freq,
        }
    }
}

/// Обёртка для использования BinaryHeap как min-кучи (по наименьшей частоте).
#[derive(Debug)]
struct HeapItem(Node);

impl Eq for HeapItem {}

impl PartialEq for HeapItem {
    fn eq(&self, other: &Self) -> bool {
        self.0.freq() == other.0.freq()
    }
}

impl Ord for HeapItem {
    fn cmp(&self, other: &Self) -> Ordering {
        // Обратный порядок: наименьшая частота получает наибольший приоритет.
        other.0.freq().cmp(&self.0.freq())
    }
}

impl PartialOrd for HeapItem {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

/// Построение таблицы частот для 256 возможных значений байта.
fn build_frequencies(data: &[u8]) -> [u64; 256] {
    let mut freqs = [0u64; 256];
    for &b in data {
        freqs[b as usize] += 1;
    }
    freqs
}

/// Построение дерева Хаффмана из таблицы частот.
fn build_tree(freqs: &[u64; 256]) -> Option<Node> {
    let mut heap = BinaryHeap::new();

    for (byte, &freq) in freqs.iter().enumerate() {
        if freq > 0 {
            heap.push(HeapItem(Node::Leaf {
                byte: byte as u8,
                freq,
            }));
        }
    }

    if heap.is_empty() {
        return None;
    }

    // Если в файле только один уникальный байт, всё равно нужен корень.
    if heap.len() == 1 {
        return heap.pop().map(|item| item.0);
    }

    while heap.len() > 1 {
        let left = heap.pop().unwrap().0;
        let right = heap.pop().unwrap().0;
        let parent = Node::Internal {
            freq: left.freq() + right.freq(),
            left: Box::new(left),
            right: Box::new(right),
        };
        heap.push(HeapItem(parent));
    }

    heap.pop().map(|item| item.0)
}

/// Рекурсивное заполнение таблицы кодов (обход дерева в глубину).
fn build_codes(node: &Node, current: &mut Vec<bool>, table: &mut [Option<Vec<bool>>; 256]) {
    match node {
        Node::Leaf { byte, .. } => {
            // Крайний случай: один уникальный символ получает код длиной 1 бит (0).
            if current.is_empty() {
                table[*byte as usize] = Some(vec![false]);
            } else {
                table[*byte as usize] = Some(current.clone());
            }
        }
        Node::Internal { left, right, .. } => {
            current.push(false);
            build_codes(left, current, table);
            current.pop();

            current.push(true);
            build_codes(right, current, table);
            current.pop();
        }
    }
}

/// Побитовый писатель для упаковки кодов Хаффмана в байты.
struct BitWriter {
    buf: Vec<u8>,
    current_byte: u8,
    bits_filled: u8,
}

impl BitWriter {
    fn new() -> Self {
        Self {
            buf: Vec::new(),
            current_byte: 0,
            bits_filled: 0,
        }
    }

    fn write_bit(&mut self, bit: bool) {
        self.current_byte <<= 1;
        if bit {
            self.current_byte |= 1;
        }
        self.bits_filled += 1;

        if self.bits_filled == 8 {
            self.buf.push(self.current_byte);
            self.current_byte = 0;
            self.bits_filled = 0;
        }
    }

    fn finish(mut self) -> Vec<u8> {
        if self.bits_filled > 0 {
            self.current_byte <<= 8 - self.bits_filled;
            self.buf.push(self.current_byte);
        }
        self.buf
    }
}

/// Побитовый читатель для распаковки кодов Хаффмана.
struct BitReader<'a> {
    data: &'a [u8],
    byte_pos: usize,
    bit_pos: u8,
}

impl<'a> BitReader<'a> {
    fn new(data: &'a [u8]) -> Self {
        Self {
            data,
            byte_pos: 0,
            bit_pos: 0,
        }
    }

    fn read_bit(&mut self) -> Option<bool> {
        if self.byte_pos >= self.data.len() {
            return None;
        }
        let byte = self.data[self.byte_pos];
        let bit = (byte >> (7 - self.bit_pos)) & 1 == 1;
        self.bit_pos += 1;
        if self.bit_pos == 8 {
            self.bit_pos = 0;
            self.byte_pos += 1;
        }
        Some(bit)
    }
}

/// Сжатие произвольного среза байтов алгоритмом Хаффмана.
/// Формат сжатого блока:
/// - `symbol_count: u16` (little-endian) — кол-во уникальных байтов (0..=256)
/// - для каждого символа: `byte: u8`, `freq: u64` (little-endian)
/// - `original_len: u64` (little-endian)
/// - `bitstream`: упакованные биты кодов
pub fn compress(data: &[u8]) -> Vec<u8> {
    let freqs = build_frequencies(data);
    let mut out = Vec::new();

    let non_zero: Vec<(u8, u64)> = freqs
        .iter()
        .enumerate()
        .filter_map(|(b, &f)| if f > 0 { Some((b as u8, f)) } else { None })
        .collect();

    // Записываем таблицу частот.
    let symbol_count = non_zero.len() as u16;
    out.extend_from_slice(&symbol_count.to_le_bytes());
    for (byte, freq) in &non_zero {
        out.push(*byte);
        out.extend_from_slice(&freq.to_le_bytes());
    }
    out.extend_from_slice(&(data.len() as u64).to_le_bytes());

    let Some(tree) = build_tree(&freqs) else {
        return out;
    };

    const NONE_CODE: Option<Vec<bool>> = None;
    let mut codes = [NONE_CODE; 256];
    let mut path = Vec::new();
    build_codes(&tree, &mut path, &mut codes);

    let mut writer = BitWriter::new();
    for &b in data {
        let code = codes[b as usize].as_ref().unwrap();
        for &bit in code {
            writer.write_bit(bit);
        }
    }

    out.extend_from_slice(&writer.finish());
    out
}

/// Распаковка блока, созданного функцией `compress`.
pub fn decompress(compressed: &[u8]) -> io::Result<Vec<u8>> {
    if compressed.len() < 2 {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "Сжатый блок повреждён (слишком короткий)",
        ));
    }

    let mut cursor = 0usize;
    let symbol_count = u16::from_le_bytes([compressed[cursor], compressed[cursor + 1]]) as usize;
    cursor += 2;

    if symbol_count > 256 {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "Некорректное число символов в таблице Хаффмана",
        ));
    }

    let mut freqs = [0u64; 256];
    for _ in 0..symbol_count {
        if cursor + 9 > compressed.len() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "Сжатый блок повреждён (неполная таблица частот)",
            ));
        }
        let byte = compressed[cursor];
        cursor += 1;
        let freq = u64::from_le_bytes(compressed[cursor..cursor + 8].try_into().unwrap());
        cursor += 8;
        freqs[byte as usize] = freq;
    }

    if cursor + 8 > compressed.len() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "Сжатый блок повреждён (отсутствует длина исходных данных)",
        ));
    }
    let original_len = u64::from_le_bytes(compressed[cursor..cursor + 8].try_into().unwrap()) as usize;
    cursor += 8;

    if original_len == 0 {
        return Ok(Vec::new());
    }

    let tree = build_tree(&freqs).ok_or_else(|| {
        io::Error::new(
            io::ErrorKind::InvalidData,
            "Не удалось восстановить дерево Хаффмана",
        )
    })?;

    let mut result = Vec::with_capacity(original_len);
    let mut reader = BitReader::new(&compressed[cursor..]);

    // Крайний случай: единственный уникальный символ.
    if let Node::Leaf { byte, .. } = tree {
        result.resize(original_len, byte);
        return Ok(result);
    }

    while result.len() < original_len {
        let mut current = &tree;
        loop {
            match current {
                Node::Leaf { byte, .. } => {
                    result.push(*byte);
                    break;
                }
                Node::Internal { left, right, .. } => {
                    let bit = reader.read_bit().ok_or_else(|| {
                        io::Error::new(
                            io::ErrorKind::UnexpectedEof,
                            "Неожиданный конец сжатого битового потока",
                        )
                    })?;
                    current = if bit { right } else { left };
                }
            }
        }
    }

    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_empty_data() {
        let data = b"";
        let compressed = compress(data);
        let decompressed = decompress(&compressed).unwrap();
        assert_eq!(data.as_slice(), decompressed.as_slice());
    }

    #[test]
    fn test_single_unique_byte() {
        let data = vec![b'A'; 1000];
        let compressed = compress(&data);
        let decompressed = decompress(&compressed).unwrap();
        assert_eq!(data, decompressed);
        assert!(compressed.len() < data.len());
    }

    #[test]
    fn test_text_roundtrip() {
        let data = "Привет, мир! Это тестовая строка для проверки алгоритма Хаффмана на Rust. aaaaaabbbbcccdde"
            .repeat(20);
        let compressed = compress(data.as_bytes());
        let decompressed = decompress(&compressed).unwrap();
        assert_eq!(data.as_bytes(), decompressed.as_slice());
        assert!(compressed.len() < data.len());
    }

    #[test]
    fn test_all_byte_values() {
        let data: Vec<u8> = (0..=255).collect();
        let compressed = compress(&data);
        let decompressed = decompress(&compressed).unwrap();
        assert_eq!(data, decompressed);
    }
}
