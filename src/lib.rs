use std::{collections::HashMap, fmt::Display};

use serde::Deserialize;

///
/// The client has a single asset account. All transactions are to and from this single asset account;
/// There are multiple clients. Transactions reference clients. If a client doesn't exist create a new record;
/// Clients are represented by u16 integers. No names, addresses, or complex client profile info;
///
/// The client ID will be unique per client though are not guaranteed to be ordered. Transactions to
/// the client account 2 could occur before transactions to the client account 1. Likewise, transaction
/// IDs (tx) are globally unique, though are also not guaranteed to be ordered. You can assume the
/// transactions occur chronologically in the file, so if transaction b appears after a in the input file
/// then you can assume b occurred chronologically after a. Whitespaces and decimal precisions
/// (up to four places past the decimal) must be accepted by your program.

type ClientId = u16;
type TxId = u32;
// Fixed-point amount scaled by 10_000 (4 decimal places)
type Amount = i64;

pub type AccountTable = HashMap<ClientId, Account>;
pub type TransactionTable = HashMap<TxId, Transaction>;
const PRECISION_SCALE: f64 = 10_000.0;

fn to_amount(a: f64) -> Amount {
    (a * PRECISION_SCALE).round() as Amount
}

fn from_amount(a: Amount) -> f64 {
    (a as f64) / PRECISION_SCALE
}

#[derive(Debug)]
pub struct Account {
    pub client_id: ClientId,
    pub available: Amount,
    pub held: Amount,
    pub total: Amount,
    pub locked: bool,
}

impl Account {
    fn default(client_id: ClientId) -> Self {
        Self {
            client_id,
            available: 0,
            held: 0,
            total: 0,
            locked: false,
        }
    }

    ///  The client's available funds should decrease by the amount disputed, their held
    ///  funds should increase by the amount disputed, while their total funds should remain the same.
    fn dispute(&mut self, kind: &Kind, amount: f64) {
        let amount = to_amount(amount);
        match kind {
            Kind::Deposit => {
                if self.available >= amount {
                    self.available -= amount;
                    self.held += amount;
                }
            }
            Kind::Withdrawal => {
                self.held += amount;
            }
            _ => return,
        }
    }
}

impl Display for Account {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let avail = from_amount(self.available);
        let held = from_amount(self.held);
        let total = from_amount(self.total);
        write!(
            f,
            "{},{},{},{},{}",
            self.client_id, avail, held, total, self.locked
        )
    }
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    Deposit,
    Withdrawal,
    Dispute,
    Resolve,
    Chargeback,
}

#[derive(Clone, Debug, Deserialize)]
pub struct Transaction {
    #[serde(rename = "type")]
    pub kind: Kind,
    #[serde(rename = "client")]
    pub client_id: ClientId,
    #[serde(rename = "tx")]
    pub tx_id: TxId,
    #[serde(default)]
    pub amount: f64,
    #[serde(default)]
    pub disputed: bool,
}

#[derive(Debug, Default)]
pub struct Ledger {
    pub accounts: AccountTable,
    pub txs: TransactionTable,
}

/// Update ledger with transaction
pub fn process_transaction(ledger: &mut Ledger, txn: Transaction) {
    if ledger.txs.get_mut(&txn.tx_id).is_some() {
        eprintln!("Transaction already processed: {}", txn.tx_id);
        return;
    }

    if txn.amount < 0.0 {
        eprintln!("Invalid amount: {}", txn.amount);
        return;
    }

    match txn.kind {
        Kind::Deposit => deposit(ledger, &txn),
        Kind::Withdrawal => withdraw(ledger, &txn),
        Kind::Dispute => dispute(ledger, &txn),
        Kind::Resolve => resolve(ledger, &txn),
        Kind::Chargeback => chargeback(ledger, &txn),
    }
}

fn get_or_create_account<'a>(
    accounts: &'a mut AccountTable,
    client_id: ClientId,
) -> &'a mut Account {
    accounts
        .entry(client_id)
        .or_insert(Account::default(client_id))
}

fn get_mut_account<'a>(
    accounts: &'a mut AccountTable,
    client_id: ClientId,
) -> Option<&'a mut Account> {
    accounts.get_mut(&client_id)
}

/// A deposit is a credit to the client's asset account, meaning it should increase the available
///  and total funds of the client account
fn deposit(ledger: &mut Ledger, txn: &Transaction) {
    let account = get_or_create_account(&mut ledger.accounts, txn.client_id);
    if account.locked {
        return;
    }
    let amount = to_amount(txn.amount);
    account.available += amount;
    account.total += amount;
    ledger.txs.insert(txn.tx_id, txn.clone());
}

/// A withdraw is a debit to the client's asset account, meaning it should decrease the available
///  and total funds of the client account
fn withdraw(ledger: &mut Ledger, txn: &Transaction) {
    if let Some(account) = get_mut_account(&mut ledger.accounts, txn.client_id) {
        if account.locked {
            return;
        }
        let amount = to_amount(txn.amount);
        if account.available >= amount {
            account.available -= amount;
            account.total -= amount;
            ledger.txs.insert(txn.tx_id, txn.clone());
        } else {
            eprintln!("Insufficient funds for withdrawal");
        }
    } else {
        eprintln!("Account not found: {}", txn.client_id);
    }
}

/// A dispute represents a client's claim that a transaction was erroneous and should be reversed.
///  The transaction shouldn't be reversed yet but the associated funds should be held.
///  This means that the clients available funds should decrease by the amount disputed, their held
///  funds should increase by the amount disputed, while their total funds should remain the same.
fn dispute(ledger: &mut Ledger, txn: &Transaction) {
    if let Some(stored) = ledger.txs.get_mut(&txn.tx_id) {
        if stored.client_id != txn.client_id || stored.disputed {
            return;
        }

        if let Some(account) = get_mut_account(&mut ledger.accounts, txn.client_id) {
            if account.locked {
                return;
            }

            account.dispute(&stored.kind, stored.amount);
            stored.disputed = true;
        } else {
            eprintln!("Transaction not found: {}", txn.tx_id);
        }
    } else {
        eprintln!("Account not found: {}", txn.client_id);
    }
}

/// A resolve represents a resolution to a dispute, releasing the associated held funds.
///  Funds that were previously disputed are no longer disputed. This means that the clients held
///  funds should decrease by the amount no longer disputed, their available funds should increase
///  by the amount no longer disputed, and their total funds should remain the same.
fn resolve(ledger: &mut Ledger, txn: &Transaction) {
    if let Some(stored) = ledger.txs.get_mut(&txn.tx_id) {
        if stored.client_id != txn.client_id || !stored.disputed {
            return;
        }

        if let Some(account) = get_mut_account(&mut ledger.accounts, txn.client_id) {
            if account.locked {
                return;
            }

            let amount = to_amount(stored.amount);
            if account.held >= amount {
                account.held -= amount;
                account.available += amount;
                stored.disputed = false;
            }
        } else {
            eprintln!("Transaction not found: {}", txn.tx_id);
        }
    } else {
        eprintln!("Account not found: {}", txn.client_id);
    }
}

/// A chargeback is the final state of a dispute and represents the client reversing a transaction.
///  Funds that were held have now been withdrawn. This means that the clients held funds and total
///  funds should decrease by the amount previously disputed. If a chargeback occurs the client's
///  account should be immediately frozen.
fn chargeback(ledger: &mut Ledger, txn: &Transaction) {
    if let Some(stored) = ledger.txs.get_mut(&txn.tx_id) {
        if stored.client_id != txn.client_id || !stored.disputed {
            return;
        }

        if let Some(account) = get_mut_account(&mut ledger.accounts, txn.client_id) {
            let amount = to_amount(stored.amount);
            if account.held >= amount {
                account.held -= amount;
                account.total -= amount;
                account.locked = true;
                stored.disputed = false;
            }
        } else {
            eprintln!("Account not found: {}", txn.client_id);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn create_deposit_tx(client_id: ClientId, tx_id: TxId, amount: f64) -> Transaction {
        Transaction {
            kind: Kind::Deposit,
            client_id,
            tx_id,
            amount,
            disputed: false,
        }
    }

    fn create_withdrawal_tx(client_id: ClientId, tx_id: TxId, amount: f64) -> Transaction {
        Transaction {
            kind: Kind::Withdrawal,
            client_id,
            tx_id,
            amount,
            disputed: false,
        }
    }

    fn create_dispute_tx(client_id: ClientId, tx_id: TxId) -> Transaction {
        Transaction {
            kind: Kind::Dispute,
            client_id,
            tx_id,
            amount: 0.0,
            disputed: false,
        }
    }

    fn create_resolve_tx(client_id: ClientId, tx_id: TxId) -> Transaction {
        Transaction {
            kind: Kind::Resolve,
            client_id,
            tx_id,
            amount: 0.0,
            disputed: true,
        }
    }

    fn create_chargeback_tx(client_id: ClientId, tx_id: TxId) -> Transaction {
        Transaction {
            kind: Kind::Chargeback,
            client_id,
            tx_id,
            amount: 0.0,
            disputed: true,
        }
    }

    fn assert_account_balanced(account: &Account) {
        assert_eq!(account.available + account.held, account.total);
    }

    #[test]
    fn test_deposit_creates_new_account() {
        let mut ledger = Ledger::default();
        let tx = create_deposit_tx(1, 1, 10.0);

        deposit(&mut ledger, &tx);

        let account = ledger.accounts.get(&1).unwrap();
        assert_eq!(account.client_id, 1);
        assert_eq!(account.available, 100_000); // 10.0 * 10_000
        assert_account_balanced(account);
        assert!(!account.locked);

        let stored_tx = ledger.txs.get(&1).unwrap();
        assert_eq!(stored_tx.client_id, 1);
        assert_eq!(stored_tx.amount, 10.0);
        assert_eq!(stored_tx.kind, Kind::Deposit);
        assert!(!stored_tx.disputed);
    }

    #[test]
    fn test_deposit_updates_existing_account() {
        let mut ledger = Ledger::default();

        let tx1 = create_deposit_tx(1, 1, 10.0);
        deposit(&mut ledger, &tx1);

        let tx2 = create_deposit_tx(1, 2, 10.0);
        deposit(&mut ledger, &tx2);

        let account = ledger.accounts.get(&1).unwrap();
        assert_eq!(account.available, 200_000); // 20.0 * 10_000
        assert_account_balanced(account);
    }

    #[test]
    fn test_withdrawal_sufficient_funds() {
        let mut ledger = Ledger::default();
        let deposit_tx = create_deposit_tx(1, 1, 10.0);
        let withdraw_tx = create_withdrawal_tx(1, 2, 10.0);

        deposit(&mut ledger, &deposit_tx);
        withdraw(&mut ledger, &withdraw_tx);

        let account = ledger.accounts.get(&1).unwrap();
        assert_eq!(account.available, 0);
        assert_account_balanced(account);
    }

    #[test]
    fn test_withdrawal_insufficient_funds() {
        let mut ledger = Ledger::default();

        let deposit_tx = create_deposit_tx(1, 1, 10.0);
        deposit(&mut ledger, &deposit_tx);

        let withdraw_tx = create_withdrawal_tx(1, 2, 15.0);
        withdraw(&mut ledger, &withdraw_tx);

        let account = ledger.accounts.get(&1).unwrap();
        assert_eq!(account.available, 100_000);
        assert_account_balanced(account);
    }

    #[test]
    fn test_dispute_deposit() {
        let mut ledger = Ledger::default();

        let deposit_tx = create_deposit_tx(1, 1, 10.0);
        deposit(&mut ledger, &deposit_tx);

        let dispute_tx = create_dispute_tx(1, 1);
        dispute(&mut ledger, &dispute_tx);

        let account = ledger.accounts.get(&1).unwrap();
        assert_eq!(account.available, 0);
        assert_account_balanced(account);

        let stored_tx = ledger.txs.get(&1).unwrap();
        assert!(stored_tx.disputed);
    }

    #[test]
    fn test_dispute_withdrawal() {
        let mut ledger = Ledger::default();

        let deposit_tx = create_deposit_tx(1, 1, 10.0);
        deposit(&mut ledger, &deposit_tx);

        let withdrawal_tx = create_withdrawal_tx(1, 2, 10.0);
        withdraw(&mut ledger, &withdrawal_tx);

        let dispute_tx = create_dispute_tx(1, 2);
        dispute(&mut ledger, &dispute_tx);

        let account = ledger.accounts.get(&1).unwrap();
        assert_eq!(account.available, 0);
        assert_eq!(account.held, 100_000);
        assert_eq!(account.total, 0);

        let stored_tx = ledger.txs.get(&2).unwrap();
        assert!(stored_tx.disputed);
    }

    #[test]
    fn test_dispute_with_insufficient_available_funds() {
        let mut ledger = Ledger::default();

        let deposit_tx = create_deposit_tx(1, 1, 10.0);
        deposit(&mut ledger, &deposit_tx);

        let withdraw_tx = create_withdrawal_tx(1, 2, 20.0);
        withdraw(&mut ledger, &withdraw_tx);

        let dispute_tx = create_dispute_tx(1, 1);
        dispute(&mut ledger, &dispute_tx);

        let account = ledger.accounts.get(&1).unwrap();
        assert_eq!(account.available, 0);
        assert_eq!(account.held, 100_000); // 10.0 * 10_000
        assert_eq!(account.total, 100_000);
    }

    #[test]
    fn test_dispute_wrong_client() {
        let mut ledger = Ledger::default();

        let deposit_tx = create_deposit_tx(1, 1, 10.0);
        deposit(&mut ledger, &deposit_tx);

        let dispute_tx = create_dispute_tx(2, 1); // Different client
        dispute(&mut ledger, &dispute_tx);

        let account = ledger.accounts.get(&1).unwrap();
        assert_eq!(account.available, 100_000);
        assert_eq!(account.held, 0);
    }

    #[test]
    fn test_dispute_nonexistent_transaction() {
        let mut ledger = Ledger::default();

        let dispute_tx = create_dispute_tx(1, 999);
        dispute(&mut ledger, &dispute_tx);

        assert!(ledger.accounts.is_empty());
    }

    #[test]
    fn test_resolve_dispute() {
        let mut ledger = Ledger::default();

        let deposit_tx = create_deposit_tx(1, 1, 10.0);
        deposit(&mut ledger, &deposit_tx);

        let dispute_tx = create_dispute_tx(1, 1);
        dispute(&mut ledger, &dispute_tx);

        let resolve_tx = create_resolve_tx(1, 1);
        resolve(&mut ledger, &resolve_tx);

        let account = ledger.accounts.get(&1).unwrap();
        assert_eq!(account.available, 100_000);
        assert_account_balanced(account);

        let stored_tx = ledger.txs.get(&1).unwrap();
        assert!(!stored_tx.disputed);
        assert!(!account.locked);
    }

    #[test]
    fn test_chargeback() {
        let mut ledger = Ledger::default();

        let deposit_tx = create_deposit_tx(1, 1, 10.0);
        deposit(&mut ledger, &deposit_tx);

        let dispute_tx = create_dispute_tx(1, 1);
        dispute(&mut ledger, &dispute_tx);

        let chargeback_tx = create_chargeback_tx(1, 1);
        chargeback(&mut ledger, &chargeback_tx);

        let account = ledger.accounts.get(&1).unwrap();
        assert_eq!(account.available, 0);
        assert_account_balanced(account);
        assert!(account.locked);

        let stored_tx = ledger.txs.get(&1).unwrap();
        assert!(!stored_tx.disputed);
    }

    #[test]
    fn test_chargeback_not_disputed() {
        let mut ledger = Ledger::default();
        let deposit_tx = create_deposit_tx(1, 1, 10.0);
        let chargeback_tx = create_chargeback_tx(1, 1);

        deposit(&mut ledger, &deposit_tx);
        chargeback(&mut ledger, &chargeback_tx);

        let account = ledger.accounts.get(&1).unwrap();
        assert_eq!(account.available, 100_000); // Unchanged
        assert_account_balanced(account);
        assert_eq!(account.locked, false);
    }

    #[test]
    fn test_locked_account_no_operations() {
        let mut ledger = Ledger::default();

        let deposit_tx = create_deposit_tx(1, 1, 10.0);
        deposit(&mut ledger, &deposit_tx);

        let dispute_tx = create_dispute_tx(1, 1);
        dispute(&mut ledger, &dispute_tx);

        let chargeback_tx = create_chargeback_tx(1, 1);
        chargeback(&mut ledger, &chargeback_tx);

        // Account is now locked
        let account = ledger.accounts.get(&1).unwrap();
        assert_eq!(account.locked, true);

        // These operations should be ignored
        let deposit_tx2 = create_deposit_tx(1, 2, 20.0);
        deposit(&mut ledger, &deposit_tx2);
        let withdraw_tx = create_withdrawal_tx(1, 3, 10.0);
        withdraw(&mut ledger, &withdraw_tx);

        let account = ledger.accounts.get(&1).unwrap();
        assert_eq!(account.available, 0);
        assert_account_balanced(account);
        assert_eq!(account.locked, true);
    }

    #[test]
    fn test_multiple_clients() {
        let mut ledger = Ledger::default();

        let deposit1 = create_deposit_tx(1, 1, 10.0);
        deposit(&mut ledger, &deposit1);

        let deposit2 = create_deposit_tx(2, 2, 20.0);
        deposit(&mut ledger, &deposit2);

        let withdraw1 = create_withdrawal_tx(1, 3, 10.0);
        withdraw(&mut ledger, &withdraw1);

        let withdraw2 = create_withdrawal_tx(2, 4, 10.0);
        withdraw(&mut ledger, &withdraw2);

        let account1 = ledger.accounts.get(&1).unwrap();
        assert_eq!(account1.available, 0);
        assert_account_balanced(account1);
        assert_eq!(account1.locked, false);

        let account2 = ledger.accounts.get(&2).unwrap();
        assert_eq!(account2.available, 100_000); // 10.0 * 10_000
        assert_account_balanced(account2);
        assert_eq!(account2.locked, false);
    }
}
