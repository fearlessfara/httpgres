#![allow(dead_code)]
// Standalone in-process microbenchmark of cached metadata and bounded text encoding.

#[path = "../src/bounded.rs"]
mod bounded;
#[path = "../src/stages.rs"]
mod stages;
include!("../src/row.rs");
fn main() {
    use std::hint::black_box;
    let mut plan = RowEncodePlan::from_columns(&[], "SELECT");
    plan.columns = (0..8)
        .map(|i| {
            let name = format!("field{i}");
            ColumnEncoder {
                json_key: escape_json_object_key(&name),
                name,
                ty: Type::TEXT,
                kind: ColumnEncodeKind::Textual,
            }
        })
        .collect();
    plan.fields = plan
        .columns
        .iter()
        .map(|c| NeonField {
            name: c.name.clone(),
            data_type_id: 25,
            table_id: 0,
            column_id: 0,
            data_type_size: -1,
            data_type_modifier: -1,
            format: "text".into(),
        })
        .collect();
    plan.fields_json = serde_json::to_vec(&plan.fields).unwrap().into();
    for text in [
        "x".to_string(),
        "London speed test ".repeat(16),
        "{\"speed\":12.5,\"name\":\"London\"}".repeat(10),
    ] {
        let mut times = vec![];
        let count = if text.len() == 1 { 150000 } else { 15000 };
        for _ in 0..7 {
            let t = std::time::Instant::now();
            for _ in 0..count {
                let mut out = Vec::new();
                let enc = FormatRowEncoder::begin_with_plan(
                    black_box(&plan),
                    true,
                    true,
                    65536,
                    false,
                    ResponseFormat::Neon,
                    &mut out,
                )
                .unwrap();
                let mut w = BoundedWrite::new(enc.buf, 65536);
                w.write_all(b"[").unwrap();
                for i in 0..8 {
                    if i > 0 {
                        w.write_all(b",").unwrap();
                    }
                    write_json_string(&mut w, black_box(&text)).unwrap();
                }
                w.write_all(b"]").unwrap();
                black_box(enc.finish_with_command("SELECT".into(), Some(1)).unwrap());
                black_box(out);
            }
            times.push(t.elapsed().as_nanos() / count);
        }
        times.sort();
        println!("{} bytes/cell {} ns", text.len(), times[3]);
    }
}
