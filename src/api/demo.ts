export const examples = [
  {
    name: "订单明细",
    sql: `SELECT
    order_no, customer, region, amount, status, ordered_at
FROM orders
WHERE amount >= 100
ORDER BY ordered_at DESC
LIMIT 100;`,
  },
  {
    name: "区域销售额",
    sql: `SELECT region, COUNT(*) AS orders,
       ROUND(SUM(amount), 2) AS revenue
FROM orders
WHERE status = '已完成'
GROUP BY region
ORDER BY revenue DESC;`,
  },
  {
    name: "库存预警",
    sql: `SELECT sku, product, stock, unit_price
FROM products
WHERE stock < 50
ORDER BY stock ASC;`,
  },
];
export const tables = [
  "customers",
  "order_items",
  "orders",
  "products",
  "shipments",
  "stores",
];
