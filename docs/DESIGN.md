# CLOB 撮合引擎设计文档

## 目录

1. [概述](#1-概述)
2. [背景知识](#2-背景知识)
3. [系统架构](#3-系统架构)
4. [数据结构设计](#4-数据结构设计)
5. [撮合算法](#5-撮合算法)
6. [对称性设计](#6-对称性设计)
7. [API设计](#7-api设计)
8. [使用示例](#8-使用示例)
9. [测试策略](#9-测试策略)
10. [扩展性考虑](#10-扩展性考虑)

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

#### CONVERT（跨问题转换撮合）- NegRisk 特有

```
场景: 多元市场中的跨问题套利

在 3 候选人选举中 (Alice, Bob, Carol):
  约束: 只有一人能赢
  等价关系: NO_A + NO_B = YES_C + $1

证明:
  - 如果 Alice 赢: NO_A = $0, NO_B = $1 → 总价值 = $1 = YES_C($1) + $1 ✓
  - 如果 Bob 赢:   NO_A = $1, NO_B = $0 → 总价值 = $1 = YES_C($0) + $1 ✓
  - 如果 Carol 赢: NO_A = $1, NO_B = $1 → 总价值 = $2 = YES_C($1) + $1 ✓

撮合示例:
  Seller_A: SELL NO_A @ $0.35
  Seller_B: SELL NO_B @ $0.35
  Buyer:    BUY YES_C @ $0.30

条件: sum(NO prices) + YES price >= 1.0 (0.35 + 0.35 + 0.30 = 1.00 ✓)

执行:
  1. Buyer 想买 YES_C，无需直接找到 YES_C 卖家
  2. 系统发现可以通过收购 NO_A + NO_B 来合成 YES_C
  3. 用 $0.70 买入 NO_A + NO_B，加上 Buyer 的 $0.30 = $1
  4. 转换后 Buyer 获得 YES_C，Sellers 获得 USDC

原理: 在 N 结果市场中，持有 N-1 个 NO tokens = YES_剩余 + $(N-2) 抵押品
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

### 4.4 OrderBook 内存结构图示

```
OrderBook (YES Token, token_id=100)
┌─────────────────────────────────────────────────────────────────────────────┐
│                                                                             │
│  bids: BTreeMap<i128, PriceLevel>           asks: BTreeMap<i128, PriceLevel>│
│  (按价格降序，key为负数)                      (按价格升序，key为正数)         │
│                                                                             │
│  key: -700_000_000_000 (price=0.70)         key: 550_000_000_000 (price=0.55)
│  ┌─────────────────────────────────┐        ┌─────────────────────────────────┐
│  │ PriceLevel { price: 0.70 }      │        │ PriceLevel { price: 0.55 }      │
│  │ ┌─────────────────────────────┐ │        │ ┌─────────────────────────────┐ │
│  │ │ VecDeque<Order> [FIFO]      │ │        │ │ VecDeque<Order> [FIFO]      │ │
│  │ │ ┌───────┐ ┌───────┐        │ │        │ │ ┌───────┐ ┌───────┐        │ │
│  │ │ │Order 1│→│Order 2│→ ...   │ │        │ │ │Order 5│→│Order 6│→ ...   │ │
│  │ │ │BUY 50 │ │BUY 30 │        │ │        │ │ │SELL 40│ │SELL 60│        │ │
│  │ │ └───────┘ └───────┘        │ │        │ │ └───────┘ └───────┘        │ │
│  │ │ total_quantity: 80          │ │        │ │ total_quantity: 100         │ │
│  │ └─────────────────────────────┘ │        │ └─────────────────────────────┘ │
│  └─────────────────────────────────┘        └─────────────────────────────────┘
│          │                                           │
│          ▼                                           ▼
│  key: -650_000_000_000 (price=0.65)         key: 600_000_000_000 (price=0.60)
│  ┌─────────────────────────────────┐        ┌─────────────────────────────────┐
│  │ PriceLevel { price: 0.65 }      │        │ PriceLevel { price: 0.60 }      │
│  │ ┌─────────────────────────────┐ │        │ ┌─────────────────────────────┐ │
│  │ │ ┌───────┐                   │ │        │ │ ┌───────┐                   │ │
│  │ │ │Order 3│                   │ │        │ │ │Order 7│                   │ │
│  │ │ │BUY 100│                   │ │        │ │ │SELL 75│                   │ │
│  │ │ └───────┘                   │ │        │ │ └───────┘                   │ │
│  │ │ total_quantity: 100          │ │        │ │ total_quantity: 75          │ │
│  │ └─────────────────────────────┘ │        │ └─────────────────────────────┘ │
│  └─────────────────────────────────┘        └─────────────────────────────────┘
│          │                                           │
│          ▼                                           ▼
│        ...                                         ...
│                                                                             │
│  order_index: HashMap<OrderId, (Side, i128)>                                │
│  ┌──────────────────────────────────────────────────────────────────────┐   │
│  │ OrderId(1) → (Buy, -700_000_000_000)                                 │   │
│  │ OrderId(2) → (Buy, -700_000_000_000)                                 │   │
│  │ OrderId(3) → (Buy, -650_000_000_000)                                 │   │
│  │ OrderId(5) → (Sell, 550_000_000_000)                                 │   │
│  │ ...                                                                  │   │
│  └──────────────────────────────────────────────────────────────────────┘   │
│                                                                             │
│  best_bid() = 0.70  (第一个bid层级)                                          │
│  best_ask() = 0.55  (第一个ask层级)                                          │
│  spread = 0.55 - 0.70 = -0.15 (负价差，有交叉机会)                            │
│                                                                             │
└─────────────────────────────────────────────────────────────────────────────┘
```

### 4.5 Market（二元市场）

```rust
pub struct Market {
    pub id: String,
    pub yes_token_id: TokenId,
    pub no_token_id: TokenId,
    pub yes_book: OrderBook,
    pub no_book: OrderBook,
}
```

#### 二元市场内存结构图示

```
Market { id: "BTC_100K", yes_token_id: 1, no_token_id: 2 }
┌─────────────────────────────────────────────────────────────────────────────┐
│                                                                             │
│  问题: "BTC 会在 2025 年达到 $100K 吗?"                                       │
│                                                                             │
│  ┌─────────────────────────────────┐  ┌─────────────────────────────────┐   │
│  │      yes_book (token_id=1)      │  │      no_book (token_id=2)       │   │
│  │      "会达到" 的订单簿            │  │      "不会达到" 的订单簿          │   │
│  ├─────────────────────────────────┤  ├─────────────────────────────────┤   │
│  │                                 │  │                                 │   │
│  │  BIDS (买YES)    ASKS (卖YES)   │  │  BIDS (买NO)     ASKS (卖NO)    │   │
│  │  ┌─────────┐    ┌─────────┐    │  │  ┌─────────┐    ┌─────────┐    │   │
│  │  │ 0.65: 50│    │ 0.68:100│    │  │  │ 0.32: 80│    │ 0.35: 60│    │   │
│  │  │ 0.60:100│    │ 0.70: 50│    │  │  │ 0.30:120│    │ 0.40:100│    │   │
│  │  │ 0.55: 75│    │ 0.75: 30│    │  │  │ 0.28: 50│    │ 0.45: 40│    │   │
│  │  └─────────┘    └─────────┘    │  │  └─────────┘    └─────────┘    │   │
│  │                                 │  │                                 │   │
│  │  买方愿意付       卖方想卖        │  │  买方愿意付       卖方想卖        │   │
│  │  ≤$0.65/YES     ≥$0.68/YES     │  │  ≤$0.32/NO      ≥$0.35/NO      │   │
│  │                                 │  │                                 │   │
│  └─────────────────────────────────┘  └─────────────────────────────────┘   │
│                                                                             │
│  ═══════════════════════════════════════════════════════════════════════   │
│                              撮合可能性分析                                  │
│  ═══════════════════════════════════════════════════════════════════════   │
│                                                                             │
│  1. COMPLEMENTARY (YES 内部):                                               │
│     best_bid=0.65 < best_ask=0.68 → 无交叉，不撮合                           │
│                                                                             │
│  2. MINT (BUY YES + BUY NO):                                                │
│     best_bid_yes=0.65 + best_bid_no=0.32 = 0.97 < 1.0 → 不触发              │
│     若 BUY YES @ 0.70 进入: 0.70 + 0.32 = 1.02 ≥ 1.0 → 触发 MINT!           │
│                                                                             │
│  3. MERGE (SELL YES + SELL NO):                                             │
│     best_ask_yes=0.68 + best_ask_no=0.35 = 1.03 > 1.0 → 不触发              │
│     若 SELL YES @ 0.30 进入: 0.30 + 0.35 = 0.65 ≤ 1.0 → 触发 MERGE!         │
│                                                                             │
└─────────────────────────────────────────────────────────────────────────────┘

对称性可视化:
┌─────────────────────────────────────────────────────────────────────────────┐
│                                                                             │
│  价格轴:  0 ◄────────────────────────────────────────────────────────► 1    │
│                                                                             │
│  YES:     ████████████████████░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░    │
│           0                 0.65  0.68                                  1   │
│                              ↑     ↑                                        │
│                          best_bid best_ask                                  │
│                                                                             │
│  NO:      ░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░████████████████████    │
│           0                                  0.32  0.35                 1   │
│                                               ↑     ↑                       │
│                                           best_bid best_ask                 │
│                                                                             │
│  对称关系: BUY YES @ 0.65 ≡ SELL NO @ 0.35  (互为补数)                       │
│           SELL YES @ 0.68 ≡ BUY NO @ 0.32   (互为补数)                       │
│                                                                             │
└─────────────────────────────────────────────────────────────────────────────┘
```

### 4.6 MultiOutcomeMarket（多元市场）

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

#### 多元市场内存结构图示 (NegRisk)

```
MultiOutcomeMarket { id: "ELECTION_2024" }
┌─────────────────────────────────────────────────────────────────────────────────────────┐
│                                                                                         │
│  问题: "谁会赢得 2024 年选举?"                                                            │
│  约束: 只有一个结果能为 YES (互斥性)                                                       │
│                                                                                         │
│  questions: Vec<Question>                                                               │
│  ┌─────────────────────────────────────────────────────────────────────────────────┐    │
│  │                                                                                 │    │
│  │  ┌─────────────────────────────────────────────────────────────────────────┐   │    │
│  │  │  Question 0: "Alice 获胜?"                                              │   │    │
│  │  │  yes_token_id: 100, no_token_id: 101                                    │   │    │
│  │  │  ┌─────────────────────────┐  ┌─────────────────────────┐               │   │    │
│  │  │  │   yes_book (YES_A)      │  │   no_book (NO_A)        │               │   │    │
│  │  │  │   token_id: 100         │  │   token_id: 101         │               │   │    │
│  │  │  │  ┌──────┐  ┌──────┐    │  │  ┌──────┐  ┌──────┐    │               │   │    │
│  │  │  │  │BIDS  │  │ASKS  │    │  │  │BIDS  │  │ASKS  │    │               │   │    │
│  │  │  │  │0.40  │  │0.45  │    │  │  │0.55  │  │0.60  │    │               │   │    │
│  │  │  │  │ :100 │  │ :80  │    │  │  │ :50  │  │ :70  │    │               │   │    │
│  │  │  │  └──────┘  └──────┘    │  │  └──────┘  └──────┘    │               │   │    │
│  │  │  └─────────────────────────┘  └─────────────────────────┘               │   │    │
│  │  └─────────────────────────────────────────────────────────────────────────┘   │    │
│  │                                        │                                        │    │
│  │  ┌─────────────────────────────────────────────────────────────────────────┐   │    │
│  │  │  Question 1: "Bob 获胜?"                                                │   │    │
│  │  │  yes_token_id: 102, no_token_id: 103                                    │   │    │
│  │  │  ┌─────────────────────────┐  ┌─────────────────────────┐               │   │    │
│  │  │  │   yes_book (YES_B)      │  │   no_book (NO_B)        │               │   │    │
│  │  │  │   token_id: 102         │  │   token_id: 103         │               │   │    │
│  │  │  │  ┌──────┐  ┌──────┐    │  │  ┌──────┐  ┌──────┐    │               │   │    │
│  │  │  │  │BIDS  │  │ASKS  │    │  │  │BIDS  │  │ASKS  │    │               │   │    │
│  │  │  │  │0.35  │  │0.38  │    │  │  │0.62  │  │0.65  │    │               │   │    │
│  │  │  │  │ :60  │  │ :90  │    │  │  │ :40  │  │ :55  │    │               │   │    │
│  │  │  │  └──────┘  └──────┘    │  │  └──────┘  └──────┘    │               │   │    │
│  │  │  └─────────────────────────┘  └─────────────────────────┘               │   │    │
│  │  └─────────────────────────────────────────────────────────────────────────┘   │    │
│  │                                        │                                        │    │
│  │  ┌─────────────────────────────────────────────────────────────────────────┐   │    │
│  │  │  Question 2: "Carol 获胜?"                                              │   │    │
│  │  │  yes_token_id: 104, no_token_id: 105                                    │   │    │
│  │  │  ┌─────────────────────────┐  ┌─────────────────────────┐               │   │    │
│  │  │  │   yes_book (YES_C)      │  │   no_book (NO_C)        │               │   │    │
│  │  │  │   token_id: 104         │  │   token_id: 105         │               │   │    │
│  │  │  │  ┌──────┐  ┌──────┐    │  │  ┌──────┐  ┌──────┐    │               │   │    │
│  │  │  │  │BIDS  │  │ASKS  │    │  │  │BIDS  │  │ASKS  │    │               │   │    │
│  │  │  │  │0.25  │  │0.28  │    │  │  │0.72  │  │0.75  │    │               │   │    │
│  │  │  │  │ :80  │  │ :50  │    │  │  │ :30  │  │ :45  │    │               │   │    │
│  │  │  │  └──────┘  └──────┘    │  │  └──────┘  └──────┘    │               │   │    │
│  │  │  └─────────────────────────┘  └─────────────────────────┘               │   │    │
│  │  └─────────────────────────────────────────────────────────────────────────┘   │    │
│  │                                                                                 │    │
│  └─────────────────────────────────────────────────────────────────────────────────┘    │
│                                                                                         │
│  token_to_question: HashMap<TokenId, usize>                                             │
│  ┌─────────────────────────────────────────────────────────────────────────────────┐    │
│  │  100 (YES_A) → 0    101 (NO_A) → 0                                              │    │
│  │  102 (YES_B) → 1    103 (NO_B) → 1                                              │    │
│  │  104 (YES_C) → 2    105 (NO_C) → 2                                              │    │
│  └─────────────────────────────────────────────────────────────────────────────────┘    │
│                                                                                         │
│  determined: false                                                                      │
│  result_index: None                                                                     │
│                                                                                         │
└─────────────────────────────────────────────────────────────────────────────────────────┘

跨问题撮合路径可视化:
┌─────────────────────────────────────────────────────────────────────────────────────────┐
│                                                                                         │
│  4 种撮合类型在多元市场中的匹配路径                                                        │
│                                                                                         │
│  ┌─────────────┐      ┌─────────────┐      ┌─────────────┐                              │
│  │ Question 0  │      │ Question 1  │      │ Question 2  │                              │
│  │ (Alice)     │      │ (Bob)       │      │ (Carol)     │                              │
│  ├──────┬──────┤      ├──────┬──────┤      ├──────┬──────┤                              │
│  │YES_A │ NO_A │      │YES_B │ NO_B │      │YES_C │ NO_C │                              │
│  │ 100  │ 101  │      │ 102  │ 103  │      │ 104  │ 105  │                              │
│  └──┬───┴──┬───┘      └──┬───┴──┬───┘      └──┬───┴──┬───┘                              │
│     │      │             │      │             │      │                                  │
│     │      │             │      │             │      │                                  │
│  ═══╪══════╪═════════════╪══════╪═════════════╪══════╪═══════════════════════════════   │
│     │      │             │      │             │      │     撮合类型                      │
│  ═══╪══════╪═════════════╪══════╪═════════════╪══════╪═══════════════════════════════   │
│     │      │             │      │             │      │                                  │
│     │◄─────────────────────────────────────────────►│                                  │
│     │         COMPLEMENTARY: BUY YES_A vs SELL YES_A (问题内)                           │
│     │                                                │                                  │
│     │◄────►│                                                                            │
│        MINT: BUY YES_A + BUY NO_A (问题内，价格和≥1)                                     │
│        MERGE: SELL YES_A + SELL NO_A (问题内，价格和≤1)                                  │
│                                                                                         │
│            │◄─────────────────────────────────────────────►│                            │
│               CONVERT: BUY YES_C + SELL NO_A + SELL NO_B   (跨问题)                     │
│                        因为: NO_A + NO_B = YES_C + $1                                   │
│                                                                                         │
└─────────────────────────────────────────────────────────────────────────────────────────┘

多元市场订单簿聚合视图:
┌─────────────────────────────────────────────────────────────────────────────────────────┐
│                                                                                         │
│  价格轴:  0 ◄───────────────────────────────────────────────────────────────────► 1     │
│                                                                                         │
│  YES_A:   ████████████░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░     │
│           0         0.40 0.45                                                    1      │
│                                                                                         │
│  YES_B:   ████████░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░     │
│           0      0.35 0.38                                                       1      │
│                                                                                         │
│  YES_C:   █████░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░     │
│           0   0.25 0.28                                                          1      │
│                                                                                         │
│  ─────────────────────────────────────────────────────────────────────────────────     │
│  价格约束检验: P(YES_A) + P(YES_B) + P(YES_C) ≈ 0.40 + 0.35 + 0.25 = 1.00 ✓             │
│  ─────────────────────────────────────────────────────────────────────────────────     │
│                                                                                         │
│  NO_A:    ░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░████████████████     │
│           0                                                   0.55 0.60          1      │
│                                                                                         │
│  NO_B:    ░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░██████████████     │
│           0                                                     0.62 0.65        1      │
│                                                                                         │
│  NO_C:    ░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░█████████     │
│           0                                                          0.72 0.75   1      │
│                                                                                         │
│  ─────────────────────────────────────────────────────────────────────────────────     │
│  CONVERT 检测: 若 BUY YES_C @ 0.30                                                      │
│    best_ask(NO_A) + best_ask(NO_B) = 0.60 + 0.65 = 1.25                                │
│    implied YES_C = 1 - 1.25 = -0.25 < 0.30 ✗ 无法触发                                   │
│                                                                                         │
│    若 SELL NO_A @ 0.35 + SELL NO_B @ 0.35:                                              │
│    sum = 0.35 + 0.35 = 0.70, implied YES_C = 0.30                                       │
│    若 BUY YES_C @ 0.30 存在 → 触发 CONVERT!                                              │
│  ─────────────────────────────────────────────────────────────────────────────────     │
│                                                                                         │
└─────────────────────────────────────────────────────────────────────────────────────────┘
```

### 4.7 Trade（成交记录）

```rust
pub struct Trade {
    pub id: u64,
    pub taker_order_id: OrderId,
    pub maker_order_id: OrderId,
    pub token_id: TokenId,
    pub match_type: MatchType,  // Complementary / Mint / Merge / Convert
    pub price: Decimal,
    pub size: Decimal,
    pub taker_side: Side,
    pub taker_fee: Decimal,
    pub maker_fee: Decimal,
    pub timestamp: u64,
}
```

### 4.8 MatchResult（撮合结果）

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

    // Phase 3: CONVERT - 跨问题转换（仅 NegRisk 多元市场）
    // BUY YES_i 可以匹配所有其他问题的 SELL NO_j
    if taker_order.remaining > Decimal::ZERO {
        self.match_cross_question_convert(market_id, &mut taker_order, &mut result)?;
    }

    // Phase 4: 剩余订单加入订单簿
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

## 6. 对称性设计

本章详细阐述 CLOB 撮合引擎如何通过数学等价关系保证市场的对称性，这是 Polymarket 设计的核心创新。

### 6.1 对称性概念

**对称性**指的是：在预测市场中，对某个结果持有"支持"和"反对"立场应该在经济上等价。这确保了：

1. **流动性聚合**：买 YES 和卖 NO 可以共享流动性
2. **无套利**：不存在无风险获利机会
3. **价格一致性**：`P(YES) + P(NO) = 1` 始终成立

```
核心等价关系:
┌─────────────────────────────────────────────────────────┐
│  BUY YES  ≡  SELL NO   (我认为会发生 = 我反对不会发生)    │
│  SELL YES ≡  BUY NO    (我反对会发生 = 我认为不会发生)    │
└─────────────────────────────────────────────────────────┘
```

### 6.2 二元市场对称性

#### 6.2.1 Token 等价关系

在二元市场中，YES 和 NO token 之间存在基本等价关系：

```
$1 USDC ⟷ 1 YES + 1 NO

证明:
- 无论事件结果如何，(YES + NO) 总价值 = $1
- 如果事件发生: YES = $1, NO = $0 → 总计 $1
- 如果不发生:   YES = $0, NO = $1 → 总计 $1
```

#### 6.2.2 四种撮合如何保证对称性

| 撮合类型 | 参与方 | 对称性保证 |
|----------|--------|------------|
| COMPLEMENTARY | BUY vs SELL 同一token | 直接交换，无需转换 |
| MINT | BUY YES + BUY NO | 用 $1 铸造新的 token 对 |
| MERGE | SELL YES + SELL NO | 销毁 token 对换回 $1 |

#### 6.2.3 MINT 对称性详解

```
场景: Alice 想买 YES，Bob 想买 NO

传统做法:
  Alice: 等待有人卖 YES ❌ 可能无流动性
  Bob:   等待有人卖 NO  ❌ 可能无流动性

MINT 对称性:
  Alice: BUY YES @ 0.60  ($60 意愿)
  Bob:   BUY NO  @ 0.50  ($50 意愿)

  条件检查: 0.60 + 0.50 = 1.10 >= 1.0 ✓

  执行:
    1. Alice 投入 $60，Bob 投入 $50，共 $110
    2. 用 $100 铸造 100 个 (YES, NO) 对
    3. Alice 获得 100 YES，Bob 获得 100 NO
    4. 剩余 $10 按比例分配

  结果: 双方都获得了想要的 token，无需等待卖方！

等价视角:
  Alice 买 YES @ 0.60 ≡ Alice 卖 NO @ 0.40 (因为 1-0.60=0.40)
  Bob   买 NO  @ 0.50 ≡ Bob   卖 YES @ 0.50

  所以 MINT 本质上是:
    Alice 卖 NO @ 0.40 → Bob
    Bob   卖 YES @ 0.50 → Alice
    + 系统铸造新 token 来完成交割
```

#### 6.2.4 MERGE 对称性详解

```
场景: Alice 持有 YES 想卖，Bob 持有 NO 想卖

传统做法:
  Alice: 等待买 YES 的人 ❌
  Bob:   等待买 NO 的人  ❌

MERGE 对称性:
  Alice: SELL YES @ 0.40  (愿意接受 $40)
  Bob:   SELL NO  @ 0.50  (愿意接受 $50)

  条件检查: 0.40 + 0.50 = 0.90 <= 1.0 ✓

  执行:
    1. Alice 投入 100 YES，Bob 投入 100 NO
    2. 100 个 (YES, NO) 对合并为 $100 USDC
    3. Alice 获得 $40，Bob 获得 $50
    4. 剩余 $10 作为盈余

  结果: 双方都卖出了持仓，无需等待买方！

等价视角:
  Alice 卖 YES @ 0.40 ≡ Alice 买 NO @ 0.60
  Bob   卖 NO  @ 0.50 ≡ Bob   买 YES @ 0.50

  MERGE 本质: 用 token 互换 + 系统回收抵押品
```

#### 6.2.5 费用对称性

费用公式设计为对称的，确保买 YES 和卖 NO 的费用相同：

```rust
fee = rate × min(price, 1 - price) × tokens

示例:
  BUY  YES @ 0.70: fee = rate × min(0.70, 0.30) × tokens = rate × 0.30 × tokens
  SELL NO  @ 0.30: fee = rate × min(0.30, 0.70) × tokens = rate × 0.30 × tokens

  → 费用完全相同！
```

```
费用分布图:

fee
 ↑
 │      ╱╲
 │     ╱  ╲
 │    ╱    ╲
 │   ╱      ╲
 │  ╱        ╲
 │ ╱          ╲
 ├────────────────→ price
 0   0.25  0.5  0.75  1.0

- 价格 0.5 时费用最高 (最不确定)
- 价格接近 0 或 1 时费用最低 (几乎确定)
```

### 6.3 NegRisk 多元市场对称性

多元市场（N 个互斥结果）的对称性更加复杂，需要额外的跨问题转换机制。

#### 6.3.1 市场结构

```
选举市场: "谁会赢？" (3 候选人)

┌──────────────────────────────────────────────────────────────┐
│  Question 0 (Alice)    Question 1 (Bob)    Question 2 (Carol) │
│  ┌─────────────────┐   ┌─────────────────┐  ┌─────────────────┐│
│  │ YES_A    NO_A   │   │ YES_B    NO_B   │  │ YES_C    NO_C   ││
│  └─────────────────┘   └─────────────────┘  └─────────────────┘│
│                                                                │
│  约束: 只有一个问题能解析为 YES (互斥性)                         │
│  价格: P(YES_A) + P(YES_B) + P(YES_C) ≈ 1                      │
└──────────────────────────────────────────────────────────────┘
```

#### 6.3.2 问题内对称性 (与二元市场相同)

每个问题内部都是一个二元市场，具有完整的 MINT/MERGE 对称性：

```
Question 0 (Alice):
  BUY YES_A + BUY NO_A → MINT
  SELL YES_A + SELL NO_A → MERGE
```

#### 6.3.3 跨问题对称性 (NegRisk 核心)

**关键洞察**: 在 N 个互斥结果中，持有 N-1 个 NO tokens 等价于持有剩余那个 YES token。

```
数学证明 (3 候选人):

NO_A + NO_B = YES_C + $1

验证各种情况:
┌────────────────┬────────────────┬────────────────┬─────────────┐
│ 结果           │ NO_A 价值      │ NO_B 价值      │ YES_C 价值  │
├────────────────┼────────────────┼────────────────┼─────────────┤
│ Alice 赢       │ $0             │ $1             │ $0          │
│ Bob 赢         │ $1             │ $0             │ $0          │
│ Carol 赢       │ $1             │ $1             │ $1          │
└────────────────┴────────────────┴────────────────┴─────────────┘

左边 (NO_A + NO_B):
  - Alice 赢: $0 + $1 = $1
  - Bob 赢:   $1 + $0 = $1
  - Carol 赢: $1 + $1 = $2

右边 (YES_C + $1):
  - Alice 赢: $0 + $1 = $1 ✓
  - Bob 赢:   $0 + $1 = $1 ✓
  - Carol 赢: $1 + $1 = $2 ✓

在所有情况下，两边价值相等！
```

#### 6.3.4 CONVERT 撮合实现

```
场景: 我想买 YES_C，但 YES_C 订单簿没有卖家

传统做法: 等待有人卖 YES_C ❌

CONVERT 对称性:
  我:        BUY  YES_C @ 0.30
  Seller_A:  SELL NO_A  @ 0.35
  Seller_B:  SELL NO_B  @ 0.35

条件检查:
  sum(NO_prices) + YES_price >= 1.0
  0.35 + 0.35 + 0.30 = 1.00 ✓

  等价形式: sum(NO_prices) <= 1 - YES_price
  0.35 + 0.35 = 0.70 <= 0.70 ✓

执行流程:
  ┌─────────────────────────────────────────────────────────┐
  │  1. 收购 NO_A @ 0.35 和 NO_B @ 0.35                      │
  │     → 支付: $0.35 + $0.35 = $0.70                       │
  │                                                         │
  │  2. 使用等价关系转换:                                     │
  │     NO_A + NO_B = YES_C + $1                            │
  │                                                         │
  │  3. 结果:                                                │
  │     - 买方获得 YES_C                                     │
  │     - 系统回收 NO_A + NO_B                               │
  │     - $0.70 (NO sellers) + $0.30 (YES buyer) = $1 抵押品 │
  └─────────────────────────────────────────────────────────┘
```

#### 6.3.5 一般化公式 (N 个结果)

```
N 结果市场中的等价关系:

∑(NO_i for i ≠ k) = YES_k + $(N-2)

示例:
  2 结果: NO_A = YES_B + $0  (即 NO_A = YES_B)
  3 结果: NO_A + NO_B = YES_C + $1
  4 结果: NO_A + NO_B + NO_C = YES_D + $2
  N 结果: ∑(N-1个NO) = YES_剩余 + $(N-2)
```

### 6.4 对称性保证总结

```
┌─────────────────────────────────────────────────────────────────┐
│                        对称性层次结构                            │
├─────────────────────────────────────────────────────────────────┤
│                                                                 │
│  Level 1: Token 等价                                            │
│  ├── $1 ⟷ YES + NO                                             │
│  └── 基础：铸造和合并操作                                         │
│                                                                 │
│  Level 2: 订单等价 (问题内)                                       │
│  ├── BUY YES @ p  ⟷  SELL NO @ (1-p)                           │
│  ├── SELL YES @ p ⟷  BUY NO @ (1-p)                            │
│  └── 实现：MINT / MERGE 撮合                                     │
│                                                                 │
│  Level 3: 跨问题等价 (NegRisk)                                   │
│  ├── ∑(NO_others) ⟷ YES_i + $(N-2)                             │
│  └── 实现：CONVERT 撮合                                          │
│                                                                 │
│  Level 4: 费用对称                                               │
│  ├── fee(BUY YES @ p) = fee(SELL NO @ (1-p))                   │
│  └── 实现：min(p, 1-p) 公式                                      │
│                                                                 │
└─────────────────────────────────────────────────────────────────┘
```

### 6.5 实现验证

对称性通过以下测试验证：

```rust
// 二元市场对称性测试
#[test] fn test_mint_symmetry()    // BUY YES + BUY NO → MINT
#[test] fn test_merge_symmetry()   // SELL YES + SELL NO → MERGE
#[test] fn test_auto_merge()       // 自动触发 MERGE

// NegRisk 对称性测试
#[test] fn test_cross_question_convert_basic()          // 基础 3 候选人转换
#[test] fn test_cross_question_convert_4_candidates()   // 4 候选人转换
#[test] fn test_cross_question_convert_partial()        // 部分成交
#[test] fn test_cross_question_convert_with_complementary() // 组合撮合
```

---

## 7. API设计

### 8.1 Exchange（二元市场API）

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

## 8. 使用示例

### 8.1 二元市场基础用法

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

### 8.2 MINT撮合示例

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

### 8.3 多元市场示例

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

## 9. 测试策略

### 9.1 单元测试

**calculator.rs 测试**：
- `test_crossing_buy_vs_sell`: 买卖交叉判断
- `test_crossing_mint`: MINT条件判断
- `test_crossing_merge`: MERGE条件判断
- `test_fee_calculation`: 费用计算验证

### 9.2 集成测试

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

### 9.3 运行测试

```bash
# 运行所有测试
cargo test

# 运行特定测试
cargo test test_mint_match

# 显示测试输出
cargo test -- --nocapture
```

---

## 10. 扩展性考虑

### 10.1 当前限制

1. **内存存储**：所有数据在内存中，重启后丢失
2. **单线程**：无并发支持
3. **无持久化**：订单和交易历史不保存
4. **简化的Token模型**：未实现实际的Token转账

### 10.2 生产级扩展方向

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

### 10.3 性能优化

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
| 0.2.0 | 2025-02 | 添加跨问题转换 (CONVERT)，完善对称性设计文档 |
