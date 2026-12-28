/**
     * Application state for the offline-first wholesale prototype.
     * Note: All data is synthetic and strictly for UX validation.
     */
    const state = {
      screen: 'dashboard',
      offline: false,
      pendingSync: 2,
      failedSync: 1,
      hasConflict: true,
      expired: false,
      cashierRole: false,
      toast: '',
      cart: [
        { sku: 'BM-101', name: 'Wheat Flour 25kg Bag', unit: 'Bag', qty: 10, price: 38500, stock: 42 },
        { sku: 'BM-204', name: 'Cooking Oil 20L Jerrycan', unit: 'Can', qty: 4, price: 72000, stock: 5 }
      ],
      selectedCustomerId: 'CUST-02',
      partialPaid: 400000,
      conflicts: [
        { id: 'CF-01', sku: 'BM-204', name: 'Cooking Oil 20L Jerrycan', localQty: 5, serverQty: 9, source: 'POS-02 / Kariakoo', time: '2026-12-28 21:44' }
      ],
      sales: [
        { id: 'SALE-2048', date: '2026-12-28 19:15', customer: 'Juma General Stores', total: 645000, paid: 645000, status: 'Paid', sync: 'Synced' },
        { id: 'SALE-2049', date: '2026-12-28 20:02', customer: 'Upendo Mini-Mart', total: 961000, paid: 400000, status: 'Partial', sync: 'Pending' },
        { id: 'SALE-2050', date: '2026-12-28 21:10', customer: 'Walk-in Cash', total: 154000, paid: 154000, status: 'Paid', sync: 'Synced' }
      ],
      products: [
        { sku: 'BM-101', name: 'Wheat Flour 25kg Bag', cat: 'Grains', unit: 'Bag (25kg)', cost: 33000, price: 38500, stock: 42 },
        { sku: 'BM-105', name: 'Sugar 50kg Sack', cat: 'Staples', unit: 'Sack (50kg)', cost: 118000, price: 132000, stock: 18 },
        { sku: 'BM-204', name: 'Cooking Oil 20L Jerrycan', cat: 'Oils', unit: 'Can (20L)', cost: 64500, price: 72000, stock: 5 },
        { sku: 'BM-309', name: 'Bar Soap Carton (24pcs)', cat: 'Household', unit: 'Carton', cost: 28000, price: 34000, stock: 64 }
      ],
      movements: [
        { time: '21:10', sku: 'BM-101', type: 'Sale', delta: -4, source: 'Main Branch', sync: 'Synced' },
        { time: '20:02', sku: 'BM-204', type: 'Sale', delta: -8, source: 'Main Branch', sync: 'Conflict' },
        { time: '16:40', sku: 'BM-105', type: 'PO Receiving', delta: 20, source: 'WH-01 Depot', sync: 'Synced' }
      ],
      customers: [
        { id: 'CUST-01', name: 'Juma General Stores', limit: 2000000, balance: 350000, overdueDays: 0 },
        { id: 'CUST-02', name: 'Upendo Mini-Mart', limit: 1500000, balance: 1120000, overdueDays: 14 },
        { id: 'CUST-03', name: 'Baraka Traders Ltd', limit: 5000000, balance: 5000000, overdueDays: 32 }
      ],
      audit: [
        { time: '21:10', user: 'A. Mrema', action: 'SALE_COMPLETED', ref: 'SALE-2050', note: 'Cash sale recorded locally' },
        { time: '20:02', user: 'A. Mrema', action: 'CREDIT_PARTIAL', ref: 'SALE-2049', note: 'Paid TZS 400,000 of 961,000' },
        { time: '18:30', user: 'Owner', action: 'STOCK_OVERRIDE', ref: 'BM-204', note: 'Supervisor allowed -2 variance' }
      ],
      modal: null
    };

    const navGroups = [
      { label: 'Dashboard', items: [
        { id: 'dashboard', name: 'Overview' }
      ]},
      { label: 'Business Administration', items: [
        { id: 'setup', name: 'Business Setup' },
        { id: 'employees', name: 'Employees & Roles' },
        { id: 'sync', name: 'Synchronization Centre', badge: () => state.hasConflict && state.conflicts.length ? { text: state.conflicts.length, cls: '' } : (state.pendingSync ? { text: state.pendingSync, cls: 'amber' } : null) },
        { id: 'licence', name: 'Licence & Devices' },
        { id: 'settings', name: 'Application Settings' }
      ]},
      { label: 'Products & Inventory', items: [
        { id: 'products', name: 'Products & Pricing' },
        { id: 'inventory', name: 'Stock & Movement Ledger' },
        { id: 'warehouses', name: 'Warehouses' }
      ]},
      { label: 'Sales & Customers', items: [
        { id: 'sales', name: 'Sales Workspace' },
        { id: 'checkout', name: 'New Sale (F2)' },
        { id: 'history', name: 'Sales History' },
        { id: 'customers', name: 'Customers & Credit' }
      ]},
      { label: 'Purchasing & Suppliers', items: [
        { id: 'purchasing', name: 'Purchase Orders & Receiving' },
        { id: 'suppliers', name: 'Suppliers' }
      ]},
      { label: 'Cash & Expenses', items: [
        { id: 'payments', name: 'Payments & Cash' },
        { id: 'expenses', name: 'Expenses' }
      ]},
      { label: 'Reports & Audit', items: [
        { id: 'reports', name: 'Reports & Analytics' },
        { id: 'audit', name: 'Audit History' }
      ]}
    ];

    const fmt = (n) => 'TZS ' + Number(n || 0).toLocaleString('en-US');

    function setToast(msg) {
      state.toast = msg;
      renderToast();
    }

    function escapeXml(val) {
      return String(val ?? '')
        .replace(/&/g, '&amp;')
        .replace(/</g, '&lt;')
        .replace(/>/g, '&gt;')
        .replace(/"/g, '&quot;');
    }

    /**
     * Generates an Excel-compatible SpreadsheetML (.xls / XML Workbook)
     * completely offline without external libraries, plus a CSV helper.
     */
    function downloadBlob(content, filename, mimeType) {
      try {
        const blob = new Blob([content], { type: mimeType });
        const url = URL.createObjectURL(blob);
        const a = document.createElement('a');
        a.href = url;
        a.download = filename;
        document.body.appendChild(a);
        a.click();
        a.remove();
        setTimeout(() => URL.revokeObjectURL(url), 1000);
        setToast(`Exported ${filename} locally (synthetic demo data).`);
      } catch (err) {
        setToast(`Export failed: ${err.message}`);
      }
    }

    function exportExcel(sheetName, headers, rows, filePrefix) {
      const headerXml = headers.map(h => `<Cell><Data ss:Type="String">${escapeXml(h)}</Data></Cell>`).join('');
      const rowsXml = rows.map(row =>
        `<Row>` + row.map(cell => {
          const isNum = typeof cell === 'number' && !Number.isNaN(cell);
          const type = isNum ? 'Number' : 'String';
          return `<Cell><Data ss:Type="${type}">${escapeXml(cell)}</Data></Cell>`;
        }).join('') + `</Row>`
      ).join('');

      const xml = `<?xml version="1.0"?>
<?mso-application progid="Excel.Sheet"?>
<Workbook xmlns="urn:schemas-microsoft-com:office:spreadsheet"
  xmlns:ss="urn:schemas-microsoft-com:office:spreadsheet">
  <Worksheet ss:Name="${escapeXml(sheetName.slice(0, 31))}">
    <Table>
      <Row>${headerXml}</Row>
      ${rowsXml}
    </Table>
  </Worksheet>
</Workbook>`;

      downloadBlob(xml, `${filePrefix}-demo.xls`, 'application/vnd.ms-excel;charset=utf-8;');
    }

    function exportCsv(headers, rows, filePrefix) {
      const lines = [headers, ...rows].map(r =>
        r.map(v => `"${String(v ?? '').replace(/"/g, '""')}"`).join(',')
      );
      downloadBlob(lines.join('\r\n'), `${filePrefix}-demo.csv`, 'text/csv;charset=utf-8;');
    }

    function exportCurrentDataset(datasetKey) {
      if (datasetKey === 'sales') {
        const headers = ['Sale Reference', 'Date', 'Customer', 'Total (TZS)', 'Paid (TZS)', 'Balance (TZS)', 'Status', 'Sync'];
        const rows = state.sales.map(s => [s.id, s.date, s.customer, s.total, s.paid, Math.max(0, s.total - s.paid), s.status, s.sync]);
        exportExcel('Sales History', headers, rows, 'sales-history');
      } else if (datasetKey === 'products') {
        const headers = ['SKU', 'Product', 'Category', 'Unit', 'Cost (TZS)', 'Wholesale Price (TZS)', 'Stock'];
        const rows = state.products.map(p => [
          p.sku, p.name, p.cat, p.unit,
          state.cashierRole ? 'RESTRICTED' : p.cost,
          p.price, p.stock
        ]);
        exportExcel('Products', headers, rows, 'products-catalog');
      } else if (datasetKey === 'inventory') {
        const headers = ['Time', 'SKU', 'Movement Type', 'Qty Delta', 'Source', 'Sync State'];
        const rows = state.movements.map(m => [m.time, m.sku, m.type, m.delta, m.source, m.sync]);
        exportExcel('Inventory Ledger', headers, rows, 'inventory-ledger');
      } else if (datasetKey === 'reports') {
        const headers = ['Report', 'Scope', 'Summary', 'Role Access'];
        const rows = [
          ['Daily Sales Summary', 'Main Branch', 1760000, 'Allowed'],
          ['Gross Margin by SKU', 'All Branches', state.cashierRole ? 'RESTRICTED' : 'Unavailable — costing method not approved', state.cashierRole ? 'Role Locked' : 'Allowed']
        ];
        exportExcel('Reports', headers, rows, 'reports-summary');
      } else if (datasetKey === 'audit') {
        const headers = ['Time', 'User', 'Action', 'Reference', 'Notes'];
        const rows = state.audit.map(a => [a.time, a.user, a.action, a.ref, a.note]);
        exportExcel('Audit History', headers, rows, 'audit-history');
      }
    }

    function toggleState(key) {
      state[key] = !state[key];
      if (key === 'hasConflict' && state.hasConflict && state.conflicts.length === 0) {
        state.conflicts.push({ id: 'CF-01', sku: 'BM-204', name: 'Cooking Oil 20L Jerrycan', localQty: 5, serverQty: 9, source: 'POS-02 / Kariakoo', time: '2026-12-28 21:44' });
      }
      render();
    }

    function go(screen) { state.screen = screen; render(); }

    function resolveConflict(id, mode) {
      state.conflicts = state.conflicts.filter(c => c.id !== id);
      if (state.conflicts.length === 0) state.hasConflict = false;
      state.audit.unshift({ time: '23:01', user: state.cashierRole ? 'Cashier' : 'Owner', action: 'CONFLICT_' + mode, ref: id, note: 'Resolved via Sync Centre' });
      setToast(`Conflict ${id} resolved with ${mode}.`);
      render();
    }

    function openReturnModal(invId) {
      const inv = state.sales.find(s => s.id === invId);
      state.modal = { type: 'return', inv };
      render();
    }

    function closeModal() { state.modal = null; render(); }

    function confirmReturn(invId) {
      const inv = state.sales.find(s => s.id === invId);
      if (inv) inv.status = 'Refunded';
      state.audit.unshift({ time: '23:01', user: state.cashierRole ? 'Cashier' : 'Owner', action: 'RETURN_REFUND', ref: invId, note: 'Partial/full return processed locally' });
      state.modal = null;
      setToast(`Return/refund logged for ${invId}.`);
      render();
    }

    function updateQty(sku, val) {
      const item = state.cart.find(c => c.sku === sku);
      if (item) item.qty = Math.max(1, parseInt(val, 10) || 1);
      render();
    }

    function completeSale() {
      if (state.expired) return;
      const total = state.cart.reduce((s, i) => s + i.qty * i.price, 0);
      const paid = Math.min(total, Number(state.partialPaid) || 0);
      const cust = state.customers.find(c => c.id === state.selectedCustomerId);
      const id = 'SALE-' + (2051 + state.sales.length);
      state.sales.unshift({
        id,
        date: '2026-12-28 23:01',
        customer: cust ? cust.name : 'Walk-in Cash',
        total,
        paid,
        status: paid >= total ? 'Paid' : 'Partial',
        sync: state.offline ? 'Pending' : 'Synced'
      });
      if (state.offline) state.pendingSync += 1;
      state.audit.unshift({ time: '23:01', user: state.cashierRole ? 'Cashier' : 'Owner', action: 'SALE_COMPLETED', ref: id, note: state.offline ? 'Saved offline to local queue' : 'Synced immediately' });
      setToast(`Created ${id} (${state.offline ? 'queued offline' : 'synced'}).`);
      go('history');
    }

    function renderSidebar() {
      const el = document.getElementById('sidebar');
      el.innerHTML = `<div class="brand"><h1>Business Manager</h1><p>Offline-First Wholesale</p></div>` +
        navGroups.map(g => `
          <div class="nav-group">
            <div class="nav-group-label">${g.label}</div>
            ${g.items.map(it => {
              const b = it.badge ? it.badge() : null;
              return `<div class="nav-item ${state.screen === it.id ? 'active' : ''}" onclick="go('${it.id}')">
                <span>${it.name}</span>
                ${b ? `<span class="nav-count ${b.cls}">${b.text}</span>` : ''}
              </div>`;
            }).join('')}
          </div>
        `).join('');
    }

    function renderToast() {
      const root = document.getElementById('toastRoot');
      if (!state.toast) { root.innerHTML = ''; return; }
      root.innerHTML = `<div class="toast-bar"><span>${escapeXml(state.toast)}</span><button class="btn btn-sm" onclick="state.toast='';renderToast();">Dismiss</button></div>`;
    }

    function renderChrome() {
      const badge = document.getElementById('syncStatusBadge');
      if (state.offline) {
        badge.className = 'badge badge-amber';
        badge.textContent = `● Offline · Pending (${state.pendingSync})`;
      } else if (state.hasConflict && state.conflicts.length) {
        badge.className = 'badge badge-red';
        badge.textContent = `● Conflict (${state.conflicts.length})`;
      } else {
        badge.className = 'badge badge-green';
        badge.textContent = `● Online · Synced`;
      }

      document.getElementById('togOffline').className = 'sim-toggle' + (state.offline ? ' on' : '');
      document.getElementById('togConflict').className = 'sim-toggle' + (state.hasConflict ? ' on danger' : '');
      document.getElementById('togExpired').className = 'sim-toggle' + (state.expired ? ' on danger' : '');
      document.getElementById('togCashier').className = 'sim-toggle' + (state.cashierRole ? ' on' : '');
      document.getElementById('roleLabel').textContent = state.cashierRole ? 'Cashier' : 'Admin';

      const banners = [];
      if (state.expired) {
        banners.push(`<div class="state-banner red"><span>Licence expired — Workspace is in Read-Only mode. Data is safe; export and licence activation remain available.</span><button class="btn btn-sm" onclick="go('licence')">Activate Licence</button></div>`);
      }
      if (state.offline) {
        banners.push(`<div class="state-banner amber"><span>Offline Mode active — Transactions save locally and queue automatically (${state.pendingSync} pending sync).</span><button class="btn btn-sm" onclick="go('sync')">View Queue</button></div>`);
      }
      if (state.hasConflict && state.conflicts.length) {
        banners.push(`<div class="state-banner red"><span>Conflicting stock update detected on ${state.conflicts[0].sku}. Manager reconciliation required.</span><button class="btn btn-sm" onclick="go('sync')">Resolve Conflict</button></div>`);
      }
      document.getElementById('globalBanners').innerHTML = banners.join('');
    }