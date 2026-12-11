use calamine::{open_workbook_auto, Data, Range, Reader};
use chrono::NaiveTime;
use std::collections::HashSet;
use std::env;
use std::fs::File;
use std::io::{BufWriter, Write};
use std::path::Path;
use std::process::exit;

fn push_clean(out: &mut String, s: &str) {
    for c in s.chars() {
        match c {
            '\r' | '\n' | '\t' => out.push(' '),
            _ => out.push(c),
        }
    }
}

fn cell_to_string(cell: &Data, out: &mut String) {
    match cell {
        Data::String(s) => push_clean(out, s),
        Data::Float(f) => out.push_str(&f.to_string()),
        Data::Int(i) => out.push_str(&i.to_string()),
        Data::Bool(b) => out.push_str(&b.to_string()),
        Data::DateTime(dt) => match dt.as_datetime() {
            Some(ndt) if ndt.time() == NaiveTime::MIN => {
                out.push_str(&ndt.format("%Y-%m-%d").to_string())
            }
            Some(ndt) => out.push_str(&ndt.format("%Y-%m-%d %H:%M:%S").to_string()),
            None => out.push_str(&dt.as_f64().to_string()),
        },
        Data::DateTimeIso(s) | Data::DurationIso(s) => push_clean(out, s),
        Data::Error(_) | Data::Empty => {}
    }
}

fn write_range(range: &Range<Data>, path: &Path) -> u64 {
    let file = File::create(path).unwrap_or_else(|e| {
        eprintln!("Cannot create {}: {}", path.display(), e);
        exit(4);
    });
    let mut w = BufWriter::new(file);

    // Preserve position: calamine's range starts at the first non-empty cell
    let (start_row, start_col) = range.start().unwrap_or((0, 0));
    for _ in 0..start_row {
        writeln!(w).unwrap();
    }
    let lead = "\t".repeat(start_col as usize);

    let mut line = String::new();
    let mut count: u64 = 0;
    for row in range.rows() {
        line.clear();
        line.push_str(&lead);
        for (i, cell) in row.iter().enumerate() {
            if i > 0 {
                line.push('\t');
            }
            cell_to_string(cell, &mut line);
        }
        line.push('\n');
        w.write_all(line.as_bytes()).expect("Write failed");

        count += 1;
        if count % 1000 == 0 {
            eprint!("\rRecords processed: {}", count);
        }
    }
    w.flush().unwrap();
    count
}

// Make a sheet name safe to use as a filename
fn safe_name(name: &str) -> String {
    let cleaned: String = name
        .chars()
        .map(|c| match c {
            '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' => '_',
            c if c.is_control() => '_',
            c => c,
        })
        .collect();
    let cleaned = cleaned.trim().trim_matches('.').to_string();
    if cleaned.is_empty() { "sheet".to_string() } else { cleaned }
}

fn main() {
    let mut all_tabs = false;
    let mut input: Option<String> = None;
    for a in env::args().skip(1) {
        if a == "-t" {
            all_tabs = true;
        } else if input.is_none() {
            input = Some(a);
        } else {
            input = None;
            break;
        }
    }
    let input = match input {
        Some(i) => i,
        None => {
            eprintln!("Usage: excel2tsv [-t] [excel_file]");
            eprintln!("  -t  export every sheet to <sheetname>.tsv");
            exit(1);
        }
    };

    let mut wb = match open_workbook_auto(&input) {
        Ok(wb) => wb,
        Err(e) => {
            eprintln!("Cannot open {}: {}", input, e);
            exit(2);
        }
    };

    if all_tabs {
        let mut used: HashSet<String> = HashSet::new();
        let mut exported = 0;
        for name in wb.sheet_names().to_owned() {
            let range = match wb.worksheet_range(&name) {
                Ok(r) => r,
                Err(e) => {
                    eprintln!("Skipping sheet '{}': {}", name, e);
                    continue;
                }
            };

            // Avoid collisions after sanitizing (case-insensitive)
            let base = safe_name(&name);
            let mut candidate = base.clone();
            let mut n = 2;
            while !used.insert(candidate.to_lowercase()) {
                candidate = format!("{}_{}", base, n);
                n += 1;
            }

            let out = Path::new(&input).with_file_name(format!("{}.tsv", candidate));
            let count = write_range(&range, &out);
            eprintln!("\rSheet '{}': {} records -> {}", name, count, out.display());
            exported += 1;
        }
        if exported == 0 {
            eprintln!("No readable sheets found");
            exit(3);
        }
    } else {
        // Use the first sheet that actually has data
        let mut chosen = None;
        for name in wb.sheet_names().to_owned() {
            match wb.worksheet_range(&name) {
                Ok(r) if !r.is_empty() => {
                    chosen = Some((name, r));
                    break;
                }
                Ok(_) => continue,
                Err(e) => eprintln!("Skipping sheet '{}': {}", name, e),
            }
        }
        let (name, range) = match chosen {
            Some(x) => x,
            None => {
                eprintln!("No readable, non-empty sheets found");
                exit(3);
            }
        };
        eprintln!("Reading sheet '{}'", name);
        let output = Path::new(&input).with_extension("tsv");
        let count = write_range(&range, &output);
        eprintln!("\rTotal records processed: {}", count);
    }
}
