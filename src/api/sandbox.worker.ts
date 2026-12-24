import initSqlJs from "sql.js";
import wasmUrl from "sql.js/dist/sql-wasm.wasm?url";
const setup = initSqlJs({ locateFile: () => wasmUrl }).then((SQL) => {
  const db = new SQL.Database();
  db.run(`
 CREATE TABLE stores(id INTEGER PRIMARY KEY,region TEXT,store TEXT);
 INSERT INTO stores VALUES (1,'上海','静安店'),(2,'北京','朝阳店'),(3,'杭州','西湖店'),(4,'深圳','南山店'),(5,'成都','锦江店'),(6,'苏州','姑苏店');
 CREATE TABLE products(sku TEXT PRIMARY KEY,product TEXT,stock INT,unit_price REAL);
 INSERT INTO products VALUES ('KB01','机械键盘',38,649),('CB02','扩展坞',15,359),('HD03','便携硬盘',82,899),('MS04','无线鼠标',24,229),('DP05','显示器',112,2399),('AU06','桌面音箱',42,1099);
 CREATE TABLE customers(id INTEGER PRIMARY KEY,customer TEXT,store_id INT REFERENCES stores(id));
 INSERT INTO customers VALUES (1,'青禾设计',1),(2,'拾光科技',2),(3,'南山工作室',4),(4,'云杉文化',3),(5,'九川商贸',5),(6,'山海数码',6),(7,'方舟科技',4),(8,'明月传媒',2);
 CREATE TABLE orders(order_no TEXT PRIMARY KEY,customer TEXT,region TEXT,amount REAL,status TEXT,ordered_at TEXT);
 WITH RECURSIVE n(i) AS(VALUES(0) UNION ALL SELECT i+1 FROM n WHERE i<95)
 INSERT INTO orders SELECT 'DH-'||(10268-i),customer,region,(2340+i*853)%3910+118.5,
 CASE i%7 WHEN 1 THEN '配送中' WHEN 3 THEN '待付款' WHEN 5 THEN '已取消' ELSE '已完成' END,
 datetime('2026-12-23 10:36:42', '-'||(i*4741)||' seconds') FROM n JOIN customers c ON c.id=i%8+1 JOIN stores s ON s.id=c.store_id;
 CREATE VIEW shipments AS SELECT order_no,region,status FROM orders WHERE status='配送中';
 CREATE VIEW order_items AS SELECT order_no, amount AS total FROM orders;
 PRAGMA query_only=ON;
 `);
  return db;
});
self.onmessage = async ({ data }) => {
  try {
    const db = await setup;
    if (!/^\s*(select|with|explain)\b/i.test(data))
      throw Error("示例库仅支持 SELECT、WITH 和 EXPLAIN");
    const stmt = db.prepare(data);
    try {
      const columns = stmt.getColumnNames();
      const rows = [];
      const columnTypes: string[] = [];
      let more = false;
      while (stmt.step()) {
        if (rows.length === 500) {
          more = true;
          break;
        }
        rows.push(
          stmt.get().map((v, i) => {
            if (v !== null)
              columnTypes[i] = typeof v === "number" ? "numeric" : "text";
            return v === null ? null : String(v);
          }),
        );
      }
      self.postMessage({ columns, rows, more, columnTypes });
    } finally {
      stmt.free();
    }
  } catch (e) {
    self.postMessage({ error: String(e) });
  }
};
