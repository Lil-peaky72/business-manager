    function screenHtml() {
      const ro = state.expired ? 'disabled' : '';
      switch (state.screen) {
        case 'login': return `
          <div class="card" style="max-width:420px;margin:40px auto;">
            <h2 style="margin-bottom:4px;color:var(--navy-900);">Sign in to Business Manager</h2>
            <p class="muted" style="margin-bottom:14px;">Offline sign-in available using cached local credentials.</p>
            <div class="field"><label>Business</label><select><option>Msimbazi Wholesale Ltd (Main Branch)</option></select></div>
            <div class="field"><label>Operator Username</label><input value="admin@msimbazi.local" /></div>
            <div class="field"><label>PIN / Password</label><input type="password" value="••••••••" /></div>
            <div style="display:flex;justify-content:space-between;align-items:center;margin-top:12px;">
              <span class="badge badge-green">● Local DB Ready</span>
              <button class="btn btn-primary" onclick="go('dashboard')">Sign In Offline</button>
            </div>
          </div>`;

        case 'setup': return `
          <div class="page-header"><div><h2>Business &amp; Branch Setup</h2><p>First-time local workspace configuration (saved offline first)</p></div></div>
          <div class="card" style="max-width:680px;">
            <div class="grid-2" style="grid-template-columns:1fr 1fr;">
              <div class="field"><label>Business Name</label><input value="Msimbazi Wholesale Ltd" /></div>
              <div class="field"><label>Base Currency</label><select><option>TZS — Tanzanian Shilling</option><option>USD — US Dollar</option></select></div>
              <div class="field"><label>Primary Branch</label><input value="Main Branch — Ilala" /></div>
              <div class="field"><label>Primary Warehouse</label><input value="WH-01 Central Depot" /></div>
            </div>
            <button class="btn btn-primary" ${ro} onclick="go('dashboard')">Save Local Configuration</button>
          </div>`;

        case 'dashboard': return `
          <div class="page-header">
            <div><h2>Main Dashboard</h2><p>Operational snapshot for Main Branch · ${state.offline ? 'Showing local offline state' : 'Synced'}</p></div>
            <div class="header-actions">
              <button class="btn btn-excel" onclick="exportCurrentDataset('sales')">Export Sales (.xls)</button>
              <button class="btn btn-primary" ${ro} onclick="go('checkout')">+ New Sale (F2)</button>
            </div>
          </div>
          <div class="kpi-row">
            <div class="card"><div class="kpi-label">Today's Sales</div><div class="kpi-value">TZS 1,760,000</div><div class="kpi-sub">3 sales recorded</div></div>
            <div class="card"><div class="kpi-label">Cash Collected</div><div class="kpi-value">TZS 1,199,000</div><div class="kpi-sub">Drawer balanced</div></div>
            <div class="card"><div class="kpi-label">Receivables Due</div><div class="kpi-value">TZS 6,470,000</div><div class="kpi-sub">2 overdue accounts</div></div>
            <div class="card"><div class="kpi-label">Low-Stock SKUs</div><div class="kpi-value" style="color:var(--red-600);">1</div><div class="kpi-sub">BM-204 Cooking Oil (5 left)</div></div>
          </div>
          <div class="grid-2">
            <div class="table-wrap">
              <table>
                <thead><tr><th>Sale Ref</th><th>Customer</th><th class="num">Total</th><th>Status</th><th>Sync</th></tr></thead>
                <tbody>${state.sales.map(s => `<tr>
                  <td><strong>${s.id}</strong></td><td>${s.customer}</td><td class="num">${fmt(s.total)}</td>
                  <td><span class="badge ${s.status==='Paid'?'badge-green':s.status==='Refunded'?'badge-red':'badge-amber'}">${s.status}</span></td>
                  <td><span class="badge ${s.sync==='Synced'?'badge-green':'badge-amber'}">${s.sync}</span></td>
                </tr>`).join('')}</tbody>
              </table>
            </div>
            <div class="card">
              <div class="kpi-label" style="margin-bottom:8px;">Action Required</div>
              <p class="muted" style="margin-bottom:8px;">• ${state.conflicts.length} stock conflict(s) in Sync Centre</p>
              <p class="muted" style="margin-bottom:8px;">• 1 customer at 100% credit limit (Baraka Traders Ltd)</p>
              <p class="muted" style="margin-bottom:12px;">• ${state.pendingSync} local transaction(s) awaiting sync</p>
              <button class="btn btn-sm" onclick="go('sync')">Open Sync Centre</button>
            </div>
          </div>`;

        case 'sales': return `
          <div class="page-header"><div><h2>Sales Workspace</h2><p>Quick actions and active shift summary</p></div></div>
          <div class="kpi-row">
            <div class="card" style="cursor:pointer;" onclick="go('checkout')"><div class="kpi-label">Quick Action</div><div class="kpi-value" style="font-size:15px;">New Sale (F2)</div><div class="kpi-sub">Open split POS checkout</div></div>
            <div class="card" style="cursor:pointer;" onclick="go('history')"><div class="kpi-label">Quick Action</div><div class="kpi-value" style="font-size:15px;">Returns &amp; Refunds</div><div class="kpi-sub">Find sale record in history</div></div>
            <div class="card" style="cursor:pointer;" onclick="go('customers')"><div class="kpi-label">Quick Action</div><div class="kpi-value" style="font-size:15px;">Receive Credit Payment</div><div class="kpi-sub">Post to customer ledger</div></div>
            <div class="card"><div class="kpi-label">Active Shift</div><div class="kpi-value" style="font-size:15px;">Open · Drawer #1</div><div class="kpi-sub">Started 08:00 AM</div></div>
          </div>`;

        case 'checkout': {
          const total = state.cart.reduce((s, i) => s + i.qty * i.price, 0);
          const insufficient = state.cart.some(i => i.qty > i.stock);
          const cust = state.customers.find(c => c.id === state.selectedCustomerId);
          const utilPct = Math.min(100, Math.round((cust.balance / cust.limit) * 100));
          const rem = Math.max(0, total - (Number(state.partialPaid) || 0));
          return `
            <div class="page-header">
              <div><h2>New Sale &amp; Checkout</h2><p>Supports cash, credit sales, partial payments, and offline queuing</p></div>
              <span class="badge ${insufficient?'badge-red':'badge-green'}">${insufficient ? 'Insufficient local stock — sale blocked' : 'Stock validated locally'}</span>
            </div>
            <div class="split-pos">
              <div class="table-wrap">
                <table>
                  <thead><tr><th>SKU / Product</th><th>Unit</th><th class="num">Qty</th><th class="num">Unit Price</th><th class="num">Line Total</th><th>Stock</th></tr></thead>
                  <tbody>${state.cart.map(i => {
                    const over = i.qty > i.stock;
                    return `<tr>
                      <td><strong>${i.sku}</strong> — ${i.name}</td>
                      <td>${i.unit}</td>
                      <td class="num"><input type="number" min="1" value="${i.qty}" onchange="updateQty('${i.sku}', this.value)" style="width:64px;text-align:right;padding:3px;" /></td>
                      <td class="num">${fmt(i.price)}</td>
                      <td class="num"><strong>${fmt(i.qty * i.price)}</strong></td>
                      <td><span class="badge ${over?'badge-red':'badge-green'}">${over ? `Short (${i.stock} avail)` : `${i.stock} avail`}</span></td>
                    </tr>`;
                  }).join('')}</tbody>
                </table>
                ${insufficient ? `<div style="padding:10px 12px;background:var(--red-50);color:var(--red-600);font-size:12px;"><strong>Insufficient stock:</strong> Sale blocked until local stock is sufficient. Multi-device offline allocation policy remains unresolved.</div>` : ''}
              </div>
              <div class="card">
                <div class="field"><label>Customer (Credit Account)</label>
                  <select onchange="state.selectedCustomerId=this.value;render();">
                    ${state.customers.map(c => `<option value="${c.id}" ${c.id===state.selectedCustomerId?'selected':''}>${c.name}</option>`).join('')}
                  </select>
                </div>
                <div style="margin-bottom:10px;">
                  <div style="display:flex;justify-content:space-between;font-size:11px;"><span>Credit Used (${utilPct}%)</span><span class="num">${fmt(cust.balance)} / ${fmt(cust.limit)}</span></div>
                  <div class="meter ${utilPct>=100?'danger':utilPct>=80?'warn':''}"><div style="width:${utilPct}%"></div></div>
                </div>
                <div class="field"><label>Amount Paid Now (Partial Payment Supported)</label>
                  <input type="number" value="${state.partialPaid}" onchange="state.partialPaid=this.value;render();" />
                </div>
                <div style="border-top:1px solid var(--slate-200);padding-top:10px;margin-top:8px;">
                  <div style="display:flex;justify-content:space-between;margin-bottom:4px;"><span>Sale Total</span><strong class="num">${fmt(total)}</strong></div>
                  <div style="display:flex;justify-content:space-between;color:var(--amber-600);font-weight:600;margin-bottom:12px;"><span>Balance to Credit</span><span class="num">${fmt(rem)}</span></div>
                  <button class="btn btn-primary" style="width:100%;" ${(state.expired || insufficient) ? 'disabled' : ''} onclick="completeSale()">
                    ${state.offline ? 'Complete Sale (Save Offline)' : 'Complete Sale'}
                  </button>
                </div>
              </div>
            </div>`;
        }

        case 'history': return `
          <div class="page-header">
            <div><h2>Sales History &amp; Details</h2><p>Includes pending sync tags, partial payments, and return/refund actions</p></div>
            <div class="header-actions">
              <button class="btn btn-excel" onclick="exportCurrentDataset('sales')">Export Excel (.xls)</button>
              <button class="btn btn-sm" onclick="exportCsv(['Sale Reference','Date','Customer','Total','Paid','Status','Sync'], state.sales.map(s=>[s.id,s.date,s.customer,s.total,s.paid,s.status,s.sync]), 'sales-history')">CSV</button>
            </div>
          </div>
          <div class="table-wrap">
            <table>
              <thead><tr><th>Sale Ref</th><th>Date</th><th>Customer</th><th class="num">Total</th><th class="num">Paid</th><th>Status</th><th>Sync</th><th>Actions</th></tr></thead>
              <tbody>${state.sales.map(s => `<tr>
                <td><strong>${s.id}</strong></td><td>${s.date}</td><td>${s.customer}</td>
                <td class="num">${fmt(s.total)}</td><td class="num">${fmt(s.paid)}</td>
                <td><span class="badge ${s.status==='Paid'?'badge-green':s.status==='Refunded'?'badge-red':'badge-amber'}">${s.status}</span></td>
                <td><span class="badge ${s.sync==='Synced'?'badge-green':'badge-amber'}">${s.sync}</span></td>
                <td><button class="btn btn-sm" ${(state.expired || s.status==='Refunded')?'disabled':''} onclick="openReturnModal('${s.id}')">Return / Refund</button></td>
              </tr>`).join('')}</tbody>
            </table>
          </div>`;

        case 'products': return `
          <div class="page-header">
            <div><h2>Products &amp; Management</h2><p>Cost price is masked when role is restricted to Cashier</p></div>
            <div class="header-actions">
              <button class="btn btn-excel" onclick="exportCurrentDataset('products')">Export Excel (.xls)</button>
              <button class="btn btn-primary" ${ro}>+ Add Product</button>
            </div>
          </div>
          <div class="table-wrap">
            <table>
              <thead><tr><th>SKU</th><th>Product Name</th><th>Category</th><th>Unit</th><th class="num">Cost</th><th class="num">Wholesale Price</th><th class="num">Stock</th></tr></thead>
              <tbody>${state.products.map(p => `<tr>
                <td><strong>${p.sku}</strong></td><td>${p.name}</td><td>${p.cat}</td><td>${p.unit}</td>
                <td class="num">${state.cashierRole ? '<span class="masked">Restricted</span>' : fmt(p.cost)}</td>
                <td class="num">${fmt(p.price)}</td>
                <td class="num"><span class="badge ${p.stock<10?'badge-red':'badge-green'}">${p.stock}</span></td>
              </tr>`).join('')}</tbody>
            </table>
          </div>`;

        case 'inventory': return `
          <div class="page-header">
            <div><h2>Inventory &amp; Stock Movements</h2><p>Append-only ledger of local sales, receipts, transfers, and adjustments</p></div>
            <button class="btn btn-excel" onclick="exportCurrentDataset('inventory')">Export Excel (.xls)</button>
          </div>
          <div class="table-wrap">
            <table>
              <thead><tr><th>Time</th><th>SKU</th><th>Movement Type</th><th class="num">Qty Delta</th><th>Source</th><th>Sync State</th></tr></thead>
              <tbody>${state.movements.map(m => `<tr>
                <td>${m.time}</td><td>${m.sku}</td><td>${m.type}</td><td class="num">${m.delta > 0 ? '+' + m.delta : m.delta}</td><td>${m.source}</td>
                <td><span class="badge ${m.sync==='Synced'?'badge-green':'badge-red'}">${m.sync}</span></td>
              </tr>`).join('')}</tbody>
            </table>
          </div>`;

        case 'warehouses': return `
          <div class="page-header"><div><h2>Warehouses</h2><p>Physical stock locations tied to branches</p></div></div>
          <div class="kpi-row" style="grid-template-columns:repeat(2,1fr);">
            <div class="card"><div class="kpi-label">WH-01 · Main Branch</div><div class="kpi-value">Central Depot</div><div class="kpi-sub">129 active SKUs · Non-zero stock (delete locked)</div></div>
            <div class="card"><div class="kpi-label">WH-02 · Satellite</div><div class="kpi-value">Kariakoo Store</div><div class="kpi-sub">48 active SKUs · 1 pending transfer</div></div>
          </div>`;

        case 'customers': return `
          <div class="page-header"><div><h2>Customers &amp; Credit Accounts</h2><p>Credit utilization, overdue balances, and payment recording</p></div></div>
          <div class="table-wrap">
            <table>
              <thead><tr><th>ID</th><th>Customer</th><th class="num">Credit Limit</th><th class="num">Balance Due</th><th class="num">Overdue Days</th><th>Status</th></tr></thead>
              <tbody>${state.customers.map(c => `<tr>
                <td><strong>${c.id}</strong></td><td>${c.name}</td><td class="num">${fmt(c.limit)}</td><td class="num">${fmt(c.balance)}</td>
                <td class="num">${c.overdueDays}</td>
                <td><span class="badge ${c.overdueDays>20?'badge-red':c.overdueDays>0?'badge-amber':'badge-green'}">${c.overdueDays>20?'Over Limit / Overdue':c.overdueDays>0?'Due Soon':'Good Standing'}</span></td>
              </tr>`).join('')}</tbody>
            </table>
          </div>`;

        case 'suppliers': return `
          <div class="page-header"><div><h2>Suppliers</h2><p>Vendor directory and payable balances</p></div></div>
          <div class="table-wrap"><table><thead><tr><th>Supplier</th><th>Terms</th><th class="num">Payable</th><th>Open POs</th></tr></thead>
          <tbody><tr><td>Bakhresa Grain Millers</td><td>Net 30</td><td class="num">${fmt(4200000)}</td><td>1</td></tr><tr><td>Pwani Oils Ltd</td><td>Net 14</td><td class="num">${fmt(1850000)}</td><td>0</td></tr></tbody></table></div>`;

        case 'purchasing': return `
          <div class="page-header"><div><h2>Purchase Orders &amp; Goods Receiving</h2><p>Partial receiving updates local stock ledger immediately</p></div></div>
          <div class="table-wrap"><table><thead><tr><th>PO #</th><th>Supplier</th><th class="num">Ordered</th><th class="num">Received</th><th>Status</th></tr></thead>
          <tbody><tr><td><strong>PO-412</strong></td><td>Bakhresa Grain Millers</td><td class="num">100 Bags</td><td class="num">60 Bags</td><td><span class="badge badge-amber">Partial Received</span></td></tr></tbody></table></div>`;

        case 'payments': return `
          <div class="page-header"><div><h2>Payments &amp; Cash Management</h2><p>Shift drawer reconciliation and payment ledger</p></div></div>
          <div class="kpi-row" style="grid-template-columns:repeat(3,1fr);">
            <div class="card"><div class="kpi-label">Expected Drawer Cash</div><div class="kpi-value">${fmt(1199000)}</div></div>
            <div class="card"><div class="kpi-label">Counted Cash</div><div class="kpi-value">${fmt(1199000)}</div></div>
            <div class="card"><div class="kpi-label">Variance</div><div class="kpi-value" style="color:var(--green-600);">TZS 0</div></div>
          </div>`;

        case 'expenses': return `
          <div class="page-header"><div><h2>Expenses</h2><p>Operating outlays with local supporting-document path tracking</p></div><button class="btn btn-primary" ${ro}>+ Record Expense</button></div>
          <div class="table-wrap"><table><thead><tr><th>Date</th><th>Category</th><th>Description</th><th class="num">Amount</th></tr></thead>
          <tbody><tr><td>2026-12-28</td><td>Transport</td><td>Delivery van fuel</td><td class="num">${fmt(65000)}</td></tr><tr><td>2026-12-27</td><td>Utilities</td><td>Prepaid electricity (LUKU)</td><td class="num">${fmt(120000)}</td></tr></tbody></table></div>`;

        case 'reports': return `
          <div class="page-header">
            <div><h2>Reports &amp; Analytics</h2><p>Margin reports are masked for restricted roles</p></div>
            <button class="btn btn-excel" onclick="exportCurrentDataset('reports')">Export Excel (.xls)</button>
          </div>
          <div class="table-wrap"><table><thead><tr><th>Report</th><th>Scope</th><th class="num">Summary</th><th>Access</th></tr></thead>
          <tbody>
            <tr><td><strong>Daily Sales Summary</strong></td><td>Main Branch</td><td class="num">${fmt(1760000)}</td><td><span class="badge badge-green">Allowed</span></td></tr>
            <tr><td><strong>Gross Margin by SKU</strong></td><td>All Branches</td><td class="num">${state.cashierRole ? '<span class="masked">Restricted</span>' : 'Unavailable — costing method not approved'}</td><td><span class="badge ${state.cashierRole?'badge-red':'badge-green'}">${state.cashierRole?'Role Locked':'Allowed'}</span></td></tr>
          </tbody></table></div>`;

        case 'employees': return `
          <div class="page-header"><div><h2>Employees &amp; Permissions</h2><p>Role-based access controls (provisional matrix)</p></div></div>
          <div class="table-wrap"><table><thead><tr><th>User</th><th>Role</th><th>Cost/Margin</th><th>Stock Override</th></tr></thead>
          <tbody><tr><td>Derick M.</td><td>Owner / Admin</td><td>Allowed</td><td>Allowed</td></tr><tr><td>A. Mrema</td><td>Cashier</td><td>Masked</td><td>Blocked</td></tr></tbody></table></div>`;

        case 'audit': return `
          <div class="page-header">
            <div><h2>Audit History</h2><p>Immutable append-only operational log</p></div>
            <button class="btn btn-excel" onclick="exportCurrentDataset('audit')">Export Excel (.xls)</button>
          </div>
          <div class="table-wrap"><table><thead><tr><th>Time</th><th>User</th><th>Action</th><th>Ref</th><th>Notes</th></tr></thead>
          <tbody>${state.audit.map(a => `<tr><td>${a.time}</td><td>${a.user}</td><td><strong>${a.action}</strong></td><td>${a.ref}</td><td>${a.note}</td></tr>`).join('')}</tbody></table></div>`;

        case 'sync': return `
          <div class="page-header"><div><h2>Synchronization Centre</h2><p>Inspect pending offline queue, failures, and resolve stock conflicts</p></div><button class="btn btn-primary" ${state.offline?'disabled':''} onclick="state.pendingSync=0;setToast('Pending queue synced.');render();">Sync Now</button></div>
          <div class="card" style="margin-bottom:12px;"><strong>Local network / multiple PCs:</strong> Not implemented in this prototype. Device-to-device coordination and offline stock allocation remain open design decisions.</div>
          <div class="kpi-row" style="grid-template-columns:repeat(3,1fr);">
            <div class="card"><div class="kpi-label">Pending Queue</div><div class="kpi-value">${state.pendingSync}</div></div>
            <div class="card"><div class="kpi-label">Sync Failures</div><div class="kpi-value" style="color:var(--amber-600);">${state.failedSync}</div></div>
            <div class="card"><div class="kpi-label">Stock Conflicts</div><div class="kpi-value" style="color:var(--red-600);">${state.conflicts.length}</div></div>
          </div>
          <div class="table-wrap">
            <table>
              <thead><tr><th>Conflict ID</th><th>SKU</th><th class="num">Local Qty</th><th class="num">Server Qty</th><th>Source Device</th><th>Resolution</th></tr></thead>
              <tbody>${state.conflicts.length ? state.conflicts.map(c => `<tr>
                <td><strong>${c.id}</strong></td><td>${c.sku} — ${c.name}</td>
                <td class="num"><strong>${c.localQty}</strong></td><td class="num"><strong>${c.serverQty}</strong></td><td>${c.source} (${c.time})</td>
                <td style="display:flex;gap:6px;">
                  <button class="btn btn-sm" ${state.cashierRole?'disabled':''} onclick="resolveConflict('${c.id}','KEEP_LOCAL')">Keep Local</button>
                  <button class="btn btn-sm" ${state.cashierRole?'disabled':''} onclick="resolveConflict('${c.id}','ACCEPT_SERVER')">Accept Server</button>
                </td>
              </tr>`).join('') : `<tr><td colspan="6" class="muted" style="text-align:center;padding:18px;">No active conflicts. Local and server snapshots are aligned.</td></tr>`}</tbody>
            </table>
          </div>`;

        case 'licence': return `
          <div class="page-header"><div><h2>Licence &amp; Device Information</h2><p>Offline grace period and device binding</p></div></div>
          <div class="card" style="max-width:520px;">
            <p style="margin-bottom:6px;"><strong>Status:</strong> <span class="badge ${state.expired?'badge-red':'badge-green'}">${state.expired?'Expired (Read-Only Mode)':'Active — Commercial Annual'}</span></p>
            <p class="muted" style="margin-bottom:10px;">Device ID: <code>WIN-DESK-8F4A-221C</code> · Offline Grace: 14 days</p>
            <div class="field"><label>Licence Key</label><input placeholder="XXXX-XXXX-XXXX-XXXX" /></div>
            <button class="btn btn-primary" onclick="state.expired=false;setToast('Licence reactivated.');render();">Activate / Renew</button>
          </div>`;

        case 'settings': return `
          <div class="page-header"><div><h2>Application Settings</h2><p>Local backup, printer, and workspace preferences</p></div></div>
          <div class="card" style="max-width:560px;">
            <div class="field"><label>Local Database Path</label><input value="C:\\ProgramData\\BusinessManager\\local.db" readonly /></div>
            <div class="field"><label>Internal Transaction Copy Width (Non-Fiscal)</label><select><option>80mm</option><option>A4</option></select><p class="muted">Internal business record only. This prototype does not issue fiscal receipts or integrate with TRA/EFD.</p></div>
            <button class="btn" onclick="setToast('Manual local backup created (synthetic demo).')">Create Manual Local Backup</button>
          </div>`;
      }
    }

    function renderModal() {
      const root = document.getElementById('modalRoot');
      if (!state.modal) { root.innerHTML = ''; return; }
      const { inv } = state.modal;
      root.innerHTML = `<div class="modal-backdrop">
        <div class="modal">
          <h3>Return &amp; Refund — ${inv.id}</h3>
          <p class="muted" style="margin-bottom:12px;">Customer: ${inv.customer} · Original Total: ${fmt(inv.total)}</p>
          <div class="field"><label>Stock Disposition</label><select><option>Restock to Sellable Inventory</option><option>Damaged / Quarantine</option></select></div>
          <div class="field"><label>Refund Method</label><select><option>Cash Refund</option><option>Reduce Open Credit Balance</option></select></div>
          <div class="field"><label>Mandatory Audit Reason</label><input value="Customer returned unopened unit" /></div>
          <div class="modal-actions">
            <button class="btn" onclick="closeModal()">Cancel</button>
            <button class="btn btn-danger" onclick="confirmReturn('${inv.id}')">Confirm Refund</button>
          </div>
        </div>
      </div>`;
    }

    function render() {
      renderSidebar();
      renderChrome();
      renderToast();
      document.getElementById('workspace').innerHTML = screenHtml();
      renderModal();
    }

    window.addEventListener('keydown', (e) => {
      if (e.key === 'F2') { e.preventDefault(); go('checkout'); }
      if (e.altKey && e.key.toLowerCase() === 's') { e.preventDefault(); go('sync'); }
    });

    render();
