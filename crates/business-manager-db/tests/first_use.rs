//! Several threads may open their first database at the same moment. SQLCipher
//! must have finished starting before any of them uses it.

use business_manager_db::Database;

#[test]
fn the_first_databases_may_be_opened_together() {
    let threads: Vec<_> = (0..8)
        .map(|_| std::thread::spawn(|| Database::open_in_memory(&[7; 32]).map(|_| ())))
        .collect();
    for thread in threads {
        thread.join().unwrap().unwrap();
    }
}
