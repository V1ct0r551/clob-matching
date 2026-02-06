# CLOB 撮合引擎设计文档

## 目录

1. [概述](#1-概述)
2. [背景知识](#2-背景知识)
3. [系统架构](#3-系统架构)
4. [数据结构设计](#4-数据结构设计)
5. [撮合算法](#5-撮合算法)
6. [API设计](#6-api设计)
7. [使用示例](#7-使用示例)
8. [测试策略](#8-测试策略)
9. [扩展性考虑](#9-扩展性考虑)

---

## 1. 概述

### 1.1 项目目标

本项目实现了一个内存中的中央限价订单簿（Central Limit Order Book, CLOB）撮合引擎，参考 Polymarket 的设计，支持：

- **二元市场**（Binary Market）：YES/NO 两个互补结果
- **多元市场**（Multi-Outcome Market）：N个互斥结果，采用 NegRisk 架构

### 1.2 核心特性

| 特性 | 说明 |
|------|------|
| 三种撮合类型 | COMPLEMENTARY、MINT、MERGE |
| 价格-时间优先 | 最优价格优先，同价格按时间FIFO |
| 部分成交 | 支持大订单拆分成多笔交易 |
| 对称费用 | Polymarket 对称费用公式 |
| 订单管理 | 下单、取消、查询订单簿 |

### 1.3 技术栈

- **语言**: Rust 2021 Edition
- **核心依赖**:
  - `rust_decimal`: 高精度十进制运算
  - `thiserror`: 错误处理

---

## 2. 背景知识

### 2.1 预测市场基础

预测市场是一种金融工具，允许交易者对未来事件的结果进行投注。每个结果被代币化，价格反映市场对该结果发生概率的共识。

```
示例：「BTC 2025年会突破 $100k 吗？」

YES Token: 当前价格 $0.65 → 市场认为 65% 概率会发生
NO Token:  当前价格 $0.35 → 市场认为 35% 概率不会发生

约束: P(YES) + P(NO) = $1.00
```

### 2.2 二元市场 vs 多元市场

#### 二元市场 (Binary Market)

```
问题: 「事件X会发生吗？」

结果空间: {YES, NO}
Token对:  YES_Token ↔ NO_Token
约束:     P(YES) + P(NO) = 1
```

#### 多元市场 (Multi-Outcome / NegRisk)

```
问题: 「谁会赢得选举？」

结果空间: {Alice, Bob, Carol, Dave}  (N=4个互斥结果)

每个结果是独立的二元问题:
  Q0: Alice赢? → YES_A / NO_A
  Q1: Bob赢?   → YES_B / NO_B
  Q2: Carol赢? → YES_C / NO_C
  Q3: Dave赢?  → YES_D / NO_D

关键约束: 只有一个问题能解析为 YES（互斥性）
价格约束: P(YES_A) + P(YES_B) + P(YES_C) + P(YES_D) ≈ 1
```

### 2.3 三种撮合类型

Polymarket 的创新在于支持三种撮合方式，最大化流动性：

#### COMPLEMENTARY（互补撮合）

```
场景: 买方 vs 卖方（传统交易）

Alice: BUY 100 YES @ $0.60   (愿意付 $60 买 100 个 YES)
Bob:   SELL 100 YES @ $0.55  (愿意以 $55 卖 100 个 YES)

条件: buy_price >= sell_price (0.60 >= 0.55 ✓)

执行:
  Bob   → 100 YES Token → Alice
  Alice → $55 USDC      → Bob

结果: Alice 获得 YES，Bob 获得 USDC
```

#### MINT（铸造撮合）

```
场景: 两个买方，分别想买 YES 和 NO

Alice: BUY 100 YES @ $0.60  (愿意付 $60)
Bob:   BUY 100 NO  @ $0.50  (愿意付 $50)

条件: price_YES + price_NO >= 1.0 (0.60 + 0.50 = 1.10 ✓)

执行:
  1. Alice 投入 $60，Bob 投入 $50，共 $110
  2. 用 $100 铸造 100 个 (YES + NO) 对
  3. Alice 获得 100 YES，Bob 获得 100 NO
  4. 剩余 $10 作为盈余分配

原理: $1 USDC 可以铸造 1 YES + 1 NO（通过 CTF splitPosition）
```

#### MERGE（合并撮合）

```
场景: 两个卖方，分别想卖 YES 和 NO

Alice: SELL 100 YES @ $0.40  (愿意以 $40 出售)
Bob:   SELL 100 NO  @ $0.50  (愿意以 $50 出售)

条件: price_YES + price_NO <= 1.0 (0.40 + 0.50 = 0.90 ✓)

执行:
  1. Alice 投入 100 YES，Bob 投入 100 NO
  2. 100 个 (YES + NO) 对合并为 $100 USDC
  3. Alice 获得 $40，Bob 获得 $50
  4. 剩余 $10 作为盈余分配

原理: 1 YES + 1 NO 可以赎回 $1 USDC（通过 CTF mergePositions）
```

### 2.4 费用公式

Polymarket 使用对称费用公式：

```
fee = fee_rate × min(price, 1 - price) × tokens
```

**特点**：

| 价格 | min(p, 1-p) | 费用倍率 |
|------|-------------|----------|
| 0.50 | 0.50 | 最高 |
| 0.20 | 0.20 | 较低 |
| 0.80 | 0.20 | 较低 |
| 0.05 | 0.05 | 很低 |
| 0.95 | 0.05 | 很低 |

**设计理由**：
- 极端价格（接近0或1）风险低，费用也低
- 中间价格（0.5附近）不确定性高，费用也高
- 买卖双方对称，公平

---

## 3. 系统架构

### 3.1 整体架构

```
┌─────────────────────────────────────────────────────────────┐
│                        用户层                                │
│  ┌─────────────┐  ┌─────────────┐  ┌─────────────────────┐ │
│  │  Exchange   │  │MultiExchange│  │   直接使用 Engine   │ │
│  │ (二元市场)  │  │ (多元市场)  │  │    (高级用户)       │ │
│  └──────┬──────┘  └──────┬──────┘  └──────────┬──────────┘ │
└─────────┼────────────────┼───────────────────┼─────────────┘
          │                │                   │
┌─────────┼────────────────┼───────────────────┼─────────────┐
│         ▼                ▼                   ▼    撮合层   │
│  ┌─────────────────────────────────────────────────────┐   │
│  │              MatchingEngine / MultiOutcomeEngine     │   │
│  │  • submit_order()   • cancel_order()                │   │
│  │  • match_complementary()  • match_complement()      │   │
│  └───────────────────────────┬─────────────────────────┘   │
└──────────────────────────────┼─────────────────────────────┘
                               │
┌──────────────────────────────┼─────────────────────────────┐
│                              ▼           订单簿层          │
│  ┌─────────────────────────────────────────────────────┐   │
│  │                    OrderBook                         │   │
│  │  ┌─────────────┐          ┌─────────────┐           │   │
│  │  │    Bids     │          │    Asks     │           │   │
│  │  │ (BTreeMap)  │          │ (BTreeMap)  │           │   │
│  │  │ 降序排列    │          │ 升序排列    │           │   │
│  │  └──────┬──────┘          └──────┬──────┘           │   │
│  │         │                        │                   │   │
│  │         ▼                        ▼                   │   │
│  │  ┌─────────────┐          ┌─────────────┐           │   │
│  │  │ PriceLevel  │          │ PriceLevel  │           │   │
│  │  │ (VecDeque)  │          │ (VecDeque)  │           │   │
│  │  │ FIFO队列    │          │ FIFO队列    │           │   │
│  │  └─────────────┘          └─────────────┘           │   │
│  └─────────────────────────────────────────────────────┘   │
└────────────────────────────────────────────────────────────┘
```

### 3.2 模块划分

```
clob-rs/
├── src/
│   ├── lib.rs              # 库入口，导出公共API
│   ├── error.rs            # 错误类型定义
│   │
│   ├── types/              # 基础数据类型
│   │   ├── mod.rs
│   │   ├── order.rs        # Order, OrderId, Side, OrderStatus
│   │   └── trade.rs        # Trade, MatchType, Fill
│   │
│   ├── orderbook/          # 订单簿实现
│   │   ├── mod.rs
│   │   ├── level.rs        # PriceLevel - 同价格订单队列
│   │   ├── book.rs         # OrderBook - 单Token订单簿
│   │   ├── market.rs       # Market - 二元市场(YES/NO)
│   │   └── multi_market.rs # MultiOutcomeMarket - 多元市场
│   │
│   └── matching/           # 撮合引擎
│       ├── mod.rs
│       ├── calculator.rs   # 价格交叉判断、费用计算
│       ├── engine.rs       # MatchingEngine - 二元市场撮合
│       └── multi_engine.rs # MultiOutcomeEngine - 多元市场撮合
│
└── tests/                  # 集成测试
    ├── matching_tests.rs
    └── multi_market_tests.rs
```

### 3.3 数据流

```
用户下单
    │
    ▼
┌───────────────────┐
│  验证订单参数     │  price ∈ (0, 1], size > 0, token存在
└─────────┬─────────┘
          │
          ▼
┌───────────────────┐
│  Phase 1:         │  在同Token订单簿中寻找对手方
│  COMPLEMENTARY    │  BUY vs SELL
└─────────┬─────────┘
          │ 若有剩余
          ▼
┌───────────────────┐
│  Phase 2:         │  在互补Token订单簿中寻找同方向订单
│  MINT / MERGE     │  BUY+BUY (MINT) 或 SELL+SELL (MERGE)
└─────────┬─────────┘
          │ 若有剩余
          ▼
┌───────────────────┐
│  Phase 3:         │  将剩余订单加入订单簿
│  REST ON BOOK     │
└─────────┬─────────┘
          │
          ▼
    返回 MatchResult
    (trades, fills, resting)
```

---

## 4. 数据结构设计

### 4.1 Order（订单）

```rust
pub struct Order {
    pub id: OrderId,          // 唯一标识
    pub maker: String,        // 下单者
    pub token_id: TokenId,    // 交易的Token
    pub side: Side,           // Buy / Sell
    pub price: Decimal,       // 价格 (0, 1]
    pub size: Decimal,        // 原始数量
    pub remaining: Decimal,   // 剩余数量
    pub fee_rate_bps: u32,    // 费率（基点）
    pub expiration: u64,      // 过期时间戳 (0=永不过期)
    pub created_at: u64,      // 创建时间戳
    pub status: OrderStatus,  // Open/PartiallyFilled/Filled/Cancelled
}
```

**设计说明**：

- `price` 使用 `Decimal` 而非 `f64`，避免浮点精度问题
- `remaining` 追踪部分成交后的剩余量
- `status` 显式跟踪订单生命周期

### 4.2 PriceLevel（价格层级）

```rust
pub struct PriceLevel {
    pub price: Decimal,           // 该层级的价格
    pub orders: VecDeque<Order>,  // FIFO队列
    pub total_quantity: Decimal,  // 总数量（缓存）
}
```

**设计说明**：

- 使用 `VecDeque` 实现FIFO（先进先出）
- `total_quantity` 缓存避免每次遍历计算

### 4.3 OrderBook（订单簿）

```rust
pub struct OrderBook {
    pub token_id: TokenId,
    bids: BTreeMap<i128, PriceLevel>,  // 买单：按价格降序
    asks: BTreeMap<i128, PriceLevel>,  // 卖单：按价格升序
    order_index: HashMap<OrderId, (Side, i128)>,  // 快速查找
}
```

**设计说明**：

- 使用 `BTreeMap` 保证价格有序
- `i128` 作为key：买单用负数实现降序，卖单用正数实现升序
- `order_index` 支持O(1)订单查找和取消

**价格到Key的转换**：

```rust
fn price_to_key(price: Decimal, side: Side) -> i128 {
    let scale = Decimal::from(1_000_000_000_000i64); // 1e12
    let scaled = (price * scale).to_i128().unwrap_or(0);
    match side {
        Side::Buy => -scaled,  // 负数 → BTreeMap降序
        Side::Sell => scaled,  // 正数 → BTreeMap升序
    }
}
```

### 4.4 Market（二元市场）

```rust
pub struct Market {
    pub id: String,
    pub yes_token_id: TokenId,
    pub no_token_id: TokenId,
    pub yes_book: OrderBook,
    pub no_book: OrderBook,
}
```

### 4.5 MultiOutcomeMarket（多元市场）

```rust
pub struct MultiOutcomeMarket {
    pub id: String,
    pub questions: Vec<Question>,      // N个二元问题
    token_to_question: HashMap<TokenId, usize>,  // Token → 问题索引
    pub determined: bool,              // 是否已决定
    pub result_index: Option<u8>,      // 胜出的问题索引
}

pub struct Question {
    pub index: u8,
    pub yes_token_id: TokenId,
    pub no_token_id: TokenId,
    pub yes_book: OrderBook,
    pub no_book: OrderBook,
}
```

**Token ID 编码方案**：

```
base_token_id = 100

Question 0: YES=100, NO=101  (base + 0*2, base + 0*2 + 1)
Question 1: YES=102, NO=103  (base + 1*2, base + 1*2 + 1)
Question 2: YES=104, NO=105  (base + 2*2, base + 2*2 + 1)
...
```

### 4.6 Trade（成交记录）

```rust
pub struct Trade {
    pub id: u64,
    pub taker_order_id: OrderId,
    pub maker_order_id: OrderId,
    pub token_id: TokenId,
    pub match_type: MatchType,  // Complementary / Mint / Merge
    pub price: Decimal,
    pub size: Decimal,
    pub taker_side: Side,
    pub taker_fee: Decimal,
    pub maker_fee: Decimal,
    pub timestamp: u64,
}
```

### 4.7 MatchResult（撮合结果）

```rust
pub struct MatchResult {
    pub taker_order_id: OrderId,
    pub trades: Vec<Trade>,   // 产生的交易
    pub fills: Vec<Fill>,     // Maker订单的成交详情
    pub resting: bool,        // 是否有剩余挂在订单簿
}
```

---

## 5. 撮合算法

### 5.1 价格交叉判断

```rust
pub fn is_crossing(order_a: &Order, order_b: &Order) -> bool {
    match (order_a.side, order_b.side) {
        // COMPLEMENTARY: 买价 >= 卖价
        (Side::Buy, Side::Sell) => order_a.price >= order_b.price,
        (Side::Sell, Side::Buy) => order_b.price >= order_a.price,

        // MINT: 两个买单价格之和 >= 1
        (Side::Buy, Side::Buy) => order_a.price + order_b.price >= ONE,

        // MERGE: 两个卖单价格之和 <= 1
        (Side::Sell, Side::Sell) => order_a.price + order_b.price <= ONE,
    }
}
```

### 5.2 费用计算

```rust
pub fn calculate_fee(fee_rate_bps: u32, price: Decimal, tokens: Decimal) -> Decimal {
    if fee_rate_bps == 0 || price.is_zero() || price >= ONE {
        return Decimal::ZERO;
    }

    let rate = Decimal::from(fee_rate_bps) / Decimal::from(10000);
    let min_price = price.min(ONE - price);

    rate * min_price * tokens
}
```

### 5.3 核心撮合流程

```rust
fn match_order(&mut self, market_id: &str, mut taker_order: Order) -> Result<MatchResult> {
    let mut result = MatchResult::new(taker_order.id);

    // Phase 1: COMPLEMENTARY - 与对手方订单撮合
    self.match_complementary(market_id, &mut taker_order, &mut result)?;

    // Phase 2: MINT/MERGE - 与互补Token的同方向订单撮合
    if taker_order.remaining > Decimal::ZERO {
        self.match_complement(market_id, &mut taker_order, &mut result)?;
    }

    // Phase 3: 剩余订单加入订单簿
    if taker_order.remaining > Decimal::ZERO && taker_order.is_active() {
        let book = self.get_book_mut(market_id, taker_order.token_id);
        book.add_order(taker_order.clone());
        result.resting = true;
    }

    Ok(result)
}
```

### 5.4 COMPLEMENTARY撮合实现

```rust
fn match_complementary(&mut self, market_id: &str, taker: &mut Order, result: &mut MatchResult) {
    loop {
        if taker.remaining.is_zero() { break; }

        // 获取对手方最优价格层级
        let level = match taker.side {
            Side::Buy => book.best_ask_level_mut(),   // 买单匹配最低卖价
            Side::Sell => book.best_bid_level_mut(), // 卖单匹配最高买价
        };

        let maker = level.front_mut();

        // 检查是否交叉
        if !is_crossing(taker, maker) { break; }

        // 计算撮合数量（取较小值）
        let size = taker.remaining.min(maker.remaining);
        let price = maker.price;  // Maker价格优先

        // 计算费用
        let taker_fee = calculate_fee(taker.fee_rate_bps, price, size);
        let maker_fee = calculate_fee(maker.fee_rate_bps, price, size);

        // 更新订单状态
        taker.fill(size);
        maker.fill(size);

        // 记录交易
        result.trades.push(Trade { ... });

        // 移除已完成的Maker订单
        if !maker.is_active() {
            level.pop_front();
        }
    }
}
```

### 5.5 MINT/MERGE撮合实现

```rust
fn match_complement(&mut self, market_id: &str, taker: &mut Order, result: &mut MatchResult) {
    let match_type = match taker.side {
        Side::Buy => MatchType::Mint,    // 两个买家 → 铸造
        Side::Sell => MatchType::Merge,  // 两个卖家 → 合并
    };

    // 获取互补Token的订单簿
    let complement_token = market.complement(taker.token_id);
    let complement_book = market.book_mut(complement_token);

    loop {
        if taker.remaining.is_zero() { break; }

        // 获取同方向订单
        let level = match taker.side {
            Side::Buy => complement_book.best_bid_level_mut(),   // 买家找买家
            Side::Sell => complement_book.best_ask_level_mut(), // 卖家找卖家
        };

        let maker = level.front_mut();

        if !is_crossing(taker, maker) { break; }

        let size = taker.remaining.min(maker.remaining);
        // MINT/MERGE使用平均价格
        let price = (taker.price + maker.price) / 2;

        // ... 同上
    }
}
```

### 5.6 Rust借用检查器处理

撮合循环中需要同时：
1. 读取订单簿找到最优订单
2. 修改订单状态
3. 创建Trade记录
4. 更新外部数据结构

**解决方案**：在作用域块内完成所有可变操作，提取必要数据后再操作：

```rust
loop {
    // 块内：获取所有需要的信息
    let match_info = {
        let level = book.best_ask_level_mut();
        let maker = level.front_mut()?;

        if !is_crossing(taker, maker) { break; }

        let size = taker.remaining.min(maker.remaining);
        let price = maker.price;
        let maker_id = maker.id;

        maker.fill(size);
        level.update_total();

        if !maker.is_active() {
            level.pop_front();
        }

        Some((maker_id, price, size, ...))
    };  // 块结束，可变借用释放

    // 块外：使用提取的数据
    let (maker_id, price, size, ...) = match_info?;
    taker.fill(size);

    let trade = self.create_trade(...);  // 现在可以借用self
    result.trades.push(trade);
}
```

---

## 6. API设计

### 6.1 Exchange（二元市场API）

```rust
pub struct Exchange {
    engine: MatchingEngine,
}

impl Exchange {
    /// 创建新实例
    pub fn new() -> Self;

    /// 创建二元市场
    /// - market_id: 市场标识符
    /// - yes_token_id: YES Token ID
    /// - no_token_id: NO Token ID
    pub fn create_market(&mut self, market_id: &str, yes_token_id: u64, no_token_id: u64);

    /// 下限价单
    /// - market_id: 市场
    /// - maker: 下单者标识
    /// - token_id: 要交易的Token
    /// - side: Buy/Sell
    /// - price: 价格 (0, 1]
    /// - size: 数量
    /// - fee_rate_bps: 费率（基点，100 = 1%）
    pub fn place_limit_order(
        &mut self,
        market_id: &str,
        maker: &str,
        token_id: u64,
        side: Side,
        price: Decimal,
        size: Decimal,
        fee_rate_bps: u32,
    ) -> Result<MatchResult>;

    /// 取消订单
    pub fn cancel_order(&mut self, order_id: u64) -> Result<Order>;

    /// 获取订单簿快照
    pub fn get_orderbook(&self, market_id: &str, token_id: u64)
        -> Result<OrderBookSnapshot>;

    /// 获取最优买价
    pub fn get_best_bid(&self, market_id: &str, token_id: u64)
        -> Result<Option<Decimal>>;

    /// 获取最优卖价
    pub fn get_best_ask(&self, market_id: &str, token_id: u64)
        -> Result<Option<Decimal>>;
}
```

### 6.2 MultiExchange（多元市场API）

```rust
pub struct MultiExchange {
    engine: MultiOutcomeEngine,
}

impl MultiExchange {
    pub fn new() -> Self;

    /// 创建多元市场
    pub fn create_market(&mut self, market_id: &str);

    /// 添加问题（结果选项）
    /// 返回 (yes_token_id, no_token_id)
    pub fn add_question(&mut self, market_id: &str, base_token_id: u64)
        -> Result<(u64, u64)>;

    /// 获取问题数量
    pub fn question_count(&self, market_id: &str) -> Result<usize>;

    /// 下限价单（同二元市场）
    pub fn place_limit_order(...) -> Result<MultiMatchResult>;

    /// 取消订单
    pub fn cancel_order(&mut self, order_id: u64) -> Result<Order>;

    /// 获取订单簿
    pub fn get_orderbook(&self, market_id: &str, token_id: u64)
        -> Result<(Vec<(Decimal, Decimal)>, Vec<(Decimal, Decimal)>)>;

    /// 决定市场结果
    /// - winning_index: 胜出的问题索引
    pub fn determine(&mut self, market_id: &str, winning_index: u8) -> Result<()>;

    /// 获取市场信息
    pub fn get_market(&self, market_id: &str) -> Option<&MultiOutcomeMarket>;
}
```

### 6.3 错误类型

```rust
#[derive(Error, Debug)]
pub enum ClobError {
    #[error("Market '{0}' not found")]
    MarketNotFound(String),

    #[error("Order {0:?} not found")]
    OrderNotFound(OrderId),

    #[error("Invalid price: {0}")]
    InvalidPrice(String),

    #[error("Invalid size: must be positive")]
    InvalidSize,

    #[error("Token {0} not found in market")]
    TokenNotInMarket(u64),
}
```

---

## 7. 使用示例

### 7.1 二元市场基础用法

```rust
use clob_rs::{Exchange, Side};
use rust_decimal_macros::dec;

fn main() {
    let mut exchange = Exchange::new();

    // 创建市场: "BTC会突破100k吗？"
    exchange.create_market("BTC_100K", 1, 2);  // YES=1, NO=2

    // Alice 卖出 100 个 YES @ $0.60
    let result = exchange.place_limit_order(
        "BTC_100K", "alice", 1, Side::Sell, dec!(0.60), dec!(100), 0
    ).unwrap();
    assert!(result.resting);  // 挂单成功

    // Bob 买入 50 个 YES @ $0.65（价格更好，会成交）
    let result = exchange.place_limit_order(
        "BTC_100K", "bob", 1, Side::Buy, dec!(0.65), dec!(50), 0
    ).unwrap();

    assert_eq!(result.trades.len(), 1);
    assert_eq!(result.trades[0].price, dec!(0.60));  // 以Maker价格成交
    assert_eq!(result.trades[0].size, dec!(50));
}
```

### 7.2 MINT撮合示例

```rust
// Charlie 想买 YES @ $0.60
exchange.place_limit_order("BTC_100K", "charlie", 1, Side::Buy, dec!(0.60), dec!(100), 0);

// David 想买 NO @ $0.50
// 因为 0.60 + 0.50 = 1.10 >= 1.0，可以MINT
let result = exchange.place_limit_order(
    "BTC_100K", "david", 2, Side::Buy, dec!(0.50), dec!(100), 0
).unwrap();

assert_eq!(result.trades[0].match_type, MatchType::Mint);
// Charlie 获得 100 YES，David 获得 100 NO
```

### 7.3 多元市场示例

```rust
use clob_rs::{MultiExchange, Side};

let mut exchange = MultiExchange::new();

// 创建选举市场
exchange.create_market("ELECTION_2024");

// 添加4个候选人
let (yes_alice, no_alice) = exchange.add_question("ELECTION_2024", 100).unwrap();
let (yes_bob, no_bob) = exchange.add_question("ELECTION_2024", 100).unwrap();
let (yes_carol, no_carol) = exchange.add_question("ELECTION_2024", 100).unwrap();
let (yes_dave, no_dave) = exchange.add_question("ELECTION_2024", 100).unwrap();

// Token IDs: Alice(100,101), Bob(102,103), Carol(104,105), Dave(106,107)

// 交易者押注不同候选人
exchange.place_limit_order("ELECTION_2024", "t1", yes_alice, Side::Buy, dec!(0.40), dec!(100), 0);
exchange.place_limit_order("ELECTION_2024", "t2", yes_bob, Side::Buy, dec!(0.30), dec!(100), 0);
exchange.place_limit_order("ELECTION_2024", "t3", yes_carol, Side::Buy, dec!(0.20), dec!(100), 0);

// 决定结果：Alice获胜
exchange.determine("ELECTION_2024", 0).unwrap();

let market = exchange.get_market("ELECTION_2024").unwrap();
assert!(market.determined);
assert_eq!(market.result_index, Some(0));
```

---

## 8. 测试策略

### 8.1 单元测试

**calculator.rs 测试**：
- `test_crossing_buy_vs_sell`: 买卖交叉判断
- `test_crossing_mint`: MINT条件判断
- `test_crossing_merge`: MERGE条件判断
- `test_fee_calculation`: 费用计算验证

### 8.2 集成测试

**matching_tests.rs**（二元市场）：

| 测试用例 | 说明 |
|----------|------|
| `test_complementary_match` | 买vs卖基本撮合 |
| `test_mint_match` | MINT撮合 |
| `test_mint_no_match_insufficient_prices` | MINT条件不满足 |
| `test_merge_match` | MERGE撮合 |
| `test_merge_no_match_excessive_prices` | MERGE条件不满足 |
| `test_partial_fill` | 部分成交 |
| `test_price_priority` | 价格优先验证 |
| `test_time_priority` | 时间优先验证 |
| `test_fee_calculation` | 费用计算集成测试 |
| `test_order_cancel` | 订单取消 |
| `test_no_crossing` | 不交叉不撮合 |

**multi_market_tests.rs**（多元市场）：

| 测试用例 | 说明 |
|----------|------|
| `test_multi_outcome_market_creation` | 市场创建和Token ID |
| `test_multi_outcome_complementary_match` | 单问题内撮合 |
| `test_multi_outcome_mint_match` | 单问题MINT |
| `test_multi_outcome_merge_match` | 单问题MERGE |
| `test_multi_outcome_different_questions` | 不同问题不撮合 |
| `test_multi_outcome_determination` | 市场决定 |
| `test_multi_outcome_orderbook` | 订单簿快照 |
| `test_multi_outcome_cancel` | 订单取消 |

### 8.3 运行测试

```bash
# 运行所有测试
cargo test

# 运行特定测试
cargo test test_mint_match

# 显示测试输出
cargo test -- --nocapture
```

---

## 9. 扩展性考虑

### 9.1 当前限制

1. **内存存储**：所有数据在内存中，重启后丢失
2. **单线程**：无并发支持
3. **无持久化**：订单和交易历史不保存
4. **简化的Token模型**：未实现实际的Token转账

### 9.2 生产级扩展方向

#### 持久化层

```rust
trait OrderRepository {
    fn save_order(&self, order: &Order) -> Result<()>;
    fn load_order(&self, id: OrderId) -> Result<Order>;
    fn load_active_orders(&self, market_id: &str) -> Result<Vec<Order>>;
}

trait TradeRepository {
    fn save_trade(&self, trade: &Trade) -> Result<()>;
    fn load_trades(&self, market_id: &str, from: u64, to: u64) -> Result<Vec<Trade>>;
}
```

#### 并发支持

```rust
use tokio::sync::RwLock;

pub struct ConcurrentExchange {
    engine: RwLock<MatchingEngine>,
}

impl ConcurrentExchange {
    pub async fn place_order(&self, ...) -> Result<MatchResult> {
        let mut engine = self.engine.write().await;
        engine.submit_order(...)
    }

    pub async fn get_orderbook(&self, ...) -> Result<OrderBookSnapshot> {
        let engine = self.engine.read().await;
        engine.get_orderbook(...)
    }
}
```

#### 事件系统

```rust
pub enum MarketEvent {
    OrderPlaced(Order),
    OrderCancelled(OrderId),
    OrderFilled { order_id: OrderId, fill: Fill },
    TradeExecuted(Trade),
    MarketDetermined { market_id: String, winning_index: u8 },
}

pub trait EventHandler {
    fn on_event(&self, event: MarketEvent);
}
```

#### 链上集成

```rust
trait TokenOperations {
    /// 铸造 YES + NO Token对
    fn split_position(&self, condition_id: &str, amount: Decimal) -> Result<()>;

    /// 合并 YES + NO Token对
    fn merge_positions(&self, condition_id: &str, amount: Decimal) -> Result<()>;

    /// 转账Token
    fn transfer(&self, token_id: TokenId, from: &str, to: &str, amount: Decimal) -> Result<()>;
}
```

### 9.3 性能优化

1. **订单簿数据结构**：考虑使用 `im` crate 的持久化数据结构支持快照
2. **批量操作**：支持批量下单/取消
3. **缓存**：缓存常用查询结果（最优价格等）
4. **分片**：按市场分片到不同实例

---

## 附录

### A. 术语表

| 术语 | 英文 | 说明 |
|------|------|------|
| 订单簿 | Order Book | 存储买卖订单的数据结构 |
| 限价单 | Limit Order | 指定价格的订单 |
| 做市商 | Maker | 提供流动性的订单方 |
| 吃单方 | Taker | 主动成交的订单方 |
| 撮合 | Matching | 配对买卖订单并执行交易 |
| 铸造 | Minting | 用抵押品创建Token对 |
| 合并 | Merging | 销毁Token对换回抵押品 |
| 基点 | Basis Points (bps) | 1 bps = 0.01% |

### B. 参考资料

1. Polymarket CTF Exchange: `ctf-exchange/src/exchange/`
2. NegRisk Adapter: `neg-risk-ctf-adapter/src/`
3. Gnosis Conditional Tokens Framework
4. Rust Decimal: https://docs.rs/rust_decimal

### C. 版本历史

| 版本 | 日期 | 变更 |
|------|------|------|
| 0.1.0 | 2024-XX | 初始版本，支持二元和多元市场 |
