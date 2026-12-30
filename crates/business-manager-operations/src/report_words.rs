//! The words people read in reports, on the screen, on paper and in a saved file.

use super::ReportKind::{self, *};

/// Title, and the group it is listed under.
pub fn title(kind: ReportKind) -> (&'static str, &'static str) {
    match kind {
        SalesByProduct => ("Sales by product", "Sales"),
        SalesByCategory => ("Sales by category", "Sales"),
        SalesByCustomer => ("Sales by customer", "Sales"),
        SalesBySeller => ("Sales by seller", "Sales"),
        SalesByBranch => ("Sales by branch", "Sales"),
        SalesByDay => ("Sales by day", "Sales"),
        SalesByMonth => ("Sales by month", "Sales"),
        PurchasesBySupplier => ("Purchases by supplier", "Purchasing"),
        PurchasesByProduct => ("Purchases by product", "Purchasing"),
        StockOnHand => ("Stock on hand", "Stock"),
        StockMovements => ("Stock movements", "Stock"),
        CustomerBalances => ("What customers owe", "Money"),
        SupplierBalances => ("What you owe suppliers", "Money"),
        Expenses => ("Expenses by kind", "Money"),
        Cash => ("Cash and accounts", "Money"),
        Profit => ("Profit estimate", "Money"),
        StaffActivity => ("Staff activity", "People"),
    }
}

pub fn heading(key: &str) -> &'static str {
    match key {
        "name" => "Name",
        "sales" | "salesCompleted" => "Sales made",
        "sold" => "Sold",
        "returned" => "Returned",
        "net" => "Net",
        "sku" => "SKU",
        "product" => "Product",
        "unit" => "Unit",
        "soldQuantity" => "Quantity sold",
        "returnedQuantity" => "Quantity returned",
        "supplier" => "Supplier",
        "orders" => "Orders",
        "deliveries" => "Deliveries",
        "invoiced" => "Invoiced",
        "credited" => "Credited",
        "paid" => "Paid",
        "accepted" => "Accepted",
        "damaged" => "Damaged",
        "deliveredCost" => "Cost at delivery",
        "priceDifference" => "Price difference",
        "location" => "Location",
        "branch" => "Branch",
        "onHand" => "On hand",
        "estimatedValue" => "Estimated value",
        "opening" => "Opening",
        "closing" => "Closing",
        "receivedIn" => "Received",
        "soldOut" => "Sold",
        "customerReturns" => "From customers",
        "supplierReturns" => "To suppliers",
        "transfers" => "Transfers",
        "adjustments" => "Adjustments",
        "customer" => "Customer",
        "phone" => "Phone",
        "days0to30" => "0–30 days",
        "days31to60" => "31–60 days",
        "days61to90" => "61–90 days",
        "daysOver90" => "Over 90 days",
        "notDue" => "Not due yet",
        "late1to30" => "1–30 days late",
        "late31to60" => "31–60 days late",
        "lateOver60" => "Over 60 days late",
        "owed" => "Owed",
        "credit" => "Credit",
        "balance" => "Balance",
        "category" => "Kind",
        "expenses" => "Expenses",
        "amount" => "Amount",
        "account" => "Account",
        "accountKind" => "Type",
        "moneyIn" => "Money in",
        "moneyOut" => "Money out",
        "line" => "Line",
        "person" => "Person",
        "events" => "Recorded events",
        "paymentsRecorded" => "Payments recorded",
        "reversalsAndReturns" => "Reversals and returns",
        "refusedAttempts" => "Refused attempts",
        _ => unreachable!("a column without a heading: {key}"),
    }
}

pub fn note(code: &str) -> &'static str {
    match code {
        "cost_moving_average" => {
            "Costs are estimates, using the moving average cost of each product."
        }
        "cost_fifo" => "Costs are estimates, taking the oldest stock as sold first (FIFO).",
        "cost_incomplete" => {
            "Some goods were recorded without a cost, so figures that depend on them are left empty."
        }
        "cash_is_not_sales" => {
            "Sales and money received are different: a sale on credit counts as a sale before it is paid."
        }
        "not_full_accounts" => {
            "This is not a full set of accounts. It leaves out loans, the wear of equipment and unpaid expenses."
        }
        "excludes_goods_on_the_way" => "Goods on the way between locations are not included.",
        "accounts_no_due_date_as_not_due" => "Invoices without a due date count as not due yet.",
        _ => unreachable!("a note without words: {code}"),
    }
}

pub fn account_kind(kind: &str) -> &'static str {
    match kind {
        "cash" => "Cash",
        "bank" => "Bank",
        _ => "Mobile money",
    }
}
