use std::fs::File;

use anyhow::Result;
use clap::{arg, command, value_parser};
use csv::ByteRecordsIntoIter;
use payments_engine::{Ledger, Transaction, process_transaction};

/// Stream transactions from a CSV file
fn stream_transactions(filename: &str) -> Result<ByteRecordsIntoIter<File>> {
    let reader = csv::ReaderBuilder::new()
        .trim(csv::Trim::All)
        .from_path(filename)?;
    Ok(reader.into_byte_records())
}

fn main() -> Result<()> {
    let default_filename = String::from("transactions.csv");
    let matches = command!()
        .arg(
            arg!(filename: [FILENAME])
                .index(1)
                .value_parser(value_parser!(String)),
        )
        .get_matches();

    let filename = matches
        .get_one::<String>("filename")
        .unwrap_or(&default_filename);

    let mut ledger = Ledger::default();
    let records = stream_transactions(filename)?;
    for record in records {
        let tx: Transaction = record?.deserialize(None)?;
        process_transaction(&mut ledger, tx);
    }

    println!("client,available,held,total,locked");
    for account in ledger.accounts.values() {
        println!("{}", account);
    }

    Ok(())
}
