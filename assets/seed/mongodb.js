// DBDock sample data for MongoDB.
// Runs once, when the data volume is created, in the configured database
// (`db`). Accented letters and other non-ASCII characters test encoding.

db.customers.insertMany([
  { _id: 1, first_name: "Zoë", last_name: "Müller", email: "zoe@example.com", city: "Zürich", notes: "UTF-8 test: Zażółć gęślą jaźń · Straße · Ærøskøbing · €", created_at: new Date() },
  { _id: 2, first_name: "Emma", last_name: "Johnson", email: "emma@example.com", city: "London", notes: null, created_at: new Date() },
  { _id: 3, first_name: "José", last_name: "García", email: "jose@example.com", city: "Madrid", notes: "Regular customer", created_at: new Date() },
  { _id: 4, first_name: "Łukasz", last_name: "Nowak-Kowalski", email: "lukasz@example.com", city: "Kraków", notes: null, created_at: new Date() },
  { _id: 5, first_name: "Chloé", last_name: "Dubois", email: "chloe@example.com", city: "Paris", notes: "Pays by bank transfer", created_at: new Date() },
]);
db.customers.createIndex({ email: 1 }, { unique: true });

db.orders.insertMany([
  { _id: 1, customer_id: 1, product: "Paperback novel", quantity: 1, price: Decimal128("39.99"), order_date: ISODate("2024-01-15") },
  { _id: 2, customer_id: 1, product: "Gel pen", quantity: 10, price: Decimal128("2.50"), order_date: ISODate("2024-02-03") },
  { _id: 3, customer_id: 2, product: "Coffee beans 1 kg", quantity: 2, price: Decimal128("64.90"), order_date: ISODate("2024-02-11") },
  { _id: 4, customer_id: 3, product: "Wireless headphones", quantity: 1, price: Decimal128("249.00"), order_date: ISODate("2024-03-01") },
  { _id: 5, customer_id: 4, product: "Squared notebook", quantity: 5, price: Decimal128("4.20"), order_date: ISODate("2024-03-07") },
  { _id: 6, customer_id: 5, product: "Bath towel", quantity: 3, price: Decimal128("29.99"), order_date: ISODate("2024-03-20") },
  { _id: 7, customer_id: 2, product: "Green tea", quantity: 4, price: Decimal128("12.75"), order_date: ISODate("2024-04-02") },
  { _id: 8, customer_id: 3, product: "Teaspoons", quantity: 6, price: Decimal128("7.10"), order_date: ISODate("2024-04-18") },
]);
db.orders.createIndex({ customer_id: 1 });

db.createView("v_customer_summary", "customers", [
  { $lookup: { from: "orders", localField: "_id", foreignField: "customer_id", as: "orders" } },
  {
    $project: {
      _id: 0,
      customer_id: "$_id",
      first_name: 1,
      last_name: 1,
      city: 1,
      order_count: { $size: "$orders" },
      order_total: {
        $sum: { $map: { input: "$orders", as: "o", in: { $multiply: ["$$o.quantity", "$$o.price"] } } },
      },
    },
  },
]);
