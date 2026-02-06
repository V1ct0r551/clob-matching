# 预测市场做市工具设计文档

## 目录

1. [概述](#1-概述)
2. [核心问题分析](#2-核心问题分析)
3. [系统架构](#3-系统架构)
4. [核心模块设计](#4-核心模块设计)
5. [做市策略](#5-做市策略)
6. [风险控制](#6-风险控制)
7. [运营配置](#7-运营配置)
8. [数据流设计](#8-数据流设计)
9. [API设计](#9-api设计)
10. [部署方案](#10-部署方案)

---

## 1. 概述

### 1.1 背景

新建预测市场面临的核心挑战是**流动性冷启动**：

```
传统困境:
┌─────────────────────────────────────────────────────────────┐
│                                                             │
│   没有流动性 ──→ 用户体验差 ──→ 没有用户 ──→ 没有流动性     │
│        ↑                                           │        │
│        └───────────────────────────────────────────┘        │
│                      死亡螺旋                                │
│                                                             │
└─────────────────────────────────────────────────────────────┘
```

### 1.2 解决方案

**镜像做市 (Mirror Market Making)**：利用上游成熟市场（如 Polymarket）的流动性，在本地市场提供做市服务。

```
┌─────────────────────────────────────────────────────────────┐
│                                                             │
│   上游市场 (Polymarket)          本地市场 (我们的平台)       │
│   ┌─────────────────────┐       ┌─────────────────────────┐ │
│   │ 深度流动性           │       │ 新市场，流动性不足       │ │
│   │ 成熟定价             │ ───→  │                         │ │
│   │ 真实市场情绪         │ 镜像  │ 做市机器人提供流动性     │ │
│   └─────────────────────┘       └─────────────────────────┘ │
│                                                             │
│   优势:                                                      │
│   1. 价格发现由上游完成，降低定价风险                         │
│   2. 流动性按需提供，成本可控                                 │
│   3. 可快速上线任意 topic                                    │
│                                                             │
└─────────────────────────────────────────────────────────────┘
```

### 1.3 目标

| 目标 | 描述 |
|------|------|
| 自动化 | 配置策略后全自动运行，无需人工干预 |
| 低延迟 | 上游价格变动后 < 1秒 同步到本地 |
| 风险可控 | 设置最大敞口、止损线等保护机制 |
| 可观测 | 完整的监控、告警、报表 |
| 易运营 | Web 管理后台，支持热更新配置 |

---

## 2. 核心问题分析

### 2.1 做市的本质

```
做市商的角色:

用户A想买 YES ──→ 做市商卖出 YES ──→ 做市商持有 NO 敞口
用户B想卖 YES ──→ 做市商买入 YES ──→ 做市商持有 YES 敞口

做市商通过 bid-ask spread 赚取利润，同时承担库存风险。
```

### 2.2 传统做市 vs 镜像做市

| 维度 | 传统做市 | 镜像做市 |
|------|---------|---------|
| 定价依据 | 自有模型/历史数据 | 上游市场实时价格 |
| 库存风险 | 需要复杂对冲策略 | 可在上游对冲 |
| 资金效率 | 需要大量流动资金 | 可按需提供 |
| 适用场景 | 成熟市场 | 新市场冷启动 |

### 2.3 镜像做市的挑战

```
挑战 1: 延迟风险
┌─────────────────────────────────────────────────────────────┐
│  上游价格 0.60 ──→ 本地报价 0.60                             │
│       │                  │                                  │
│       ▼                  │                                  │
│  上游价格变为 0.55       │ 延迟期间有人成交                  │
│       │                  │ 做市商以 0.60 买入                │
│       ▼                  │ 实际价值只有 0.55                 │
│  本地报价更新为 0.55 ────┘ 损失 $0.05/token                  │
└─────────────────────────────────────────────────────────────┘

解决方案:
  - 增加 spread 缓冲
  - 限制单笔最大成交量
  - 价格剧烈变动时暂停报价

挑战 2: 库存累积
┌─────────────────────────────────────────────────────────────┐
│  如果本地市场持续单边成交 (只有买/只有卖)                     │
│  做市商会累积大量单边头寸                                    │
│                                                             │
│  例: 用户持续买入 YES                                        │
│      做市商累积大量 NO 头寸                                  │
│      如果最终结果是 YES，做市商亏损                          │
└─────────────────────────────────────────────────────────────┘

解决方案:
  - 设置最大敞口限制
  - 达到阈值后在上游对冲
  - 动态调整 spread (敞口越大，spread 越宽)

挑战 3: 上游市场风险
┌─────────────────────────────────────────────────────────────┐
│  - 上游 API 不可用                                          │
│  - 上游市场被操纵                                           │
│  - 上游与本地结算结果不一致                                  │
└─────────────────────────────────────────────────────────────┘

解决方案:
  - 多数据源交叉验证
  - 价格异常检测
  - 结算前人工确认
```

---

## 3. 系统架构

### 3.1 整体架构

```
┌─────────────────────────────────────────────────────────────────────────────┐
│                              做市系统架构                                    │
├─────────────────────────────────────────────────────────────────────────────┤
│                                                                             │
│  ┌─────────────────────────────────────────────────────────────────────┐   │
│  │                         运营管理层                                   │   │
│  │  ┌─────────────┐  ┌─────────────┐  ┌─────────────┐  ┌────────────┐  │   │
│  │  │ Web 管理后台 │  │  监控告警   │  │  报表分析   │  │  配置中心  │  │   │
│  │  └─────────────┘  └─────────────┘  └─────────────┘  └────────────┘  │   │
│  └───────────────────────────────┬─────────────────────────────────────┘   │
│                                  │                                          │
│  ┌───────────────────────────────┼─────────────────────────────────────┐   │
│  │                         策略引擎层                                   │   │
│  │                               │                                      │   │
│  │  ┌─────────────┐  ┌──────────┴──────────┐  ┌─────────────────────┐  │   │
│  │  │  Topic 管理  │  │    做市策略引擎      │  │    风控引擎         │  │   │
│  │  │  - 同步上游  │  │  - 价格计算          │  │  - 敞口控制        │  │   │
│  │  │  - 市场映射  │  │  - Spread 调整       │  │  - 止损熔断        │  │   │
│  │  │  - 状态管理  │  │  - 订单生成          │  │  - 异常检测        │  │   │
│  │  └─────────────┘  └─────────────────────┘  └─────────────────────┘  │   │
│  └───────────────────────────────┬─────────────────────────────────────┘   │
│                                  │                                          │
│  ┌───────────────────────────────┼─────────────────────────────────────┐   │
│  │                         数据采集层                                   │   │
│  │                               │                                      │   │
│  │  ┌─────────────┐  ┌──────────┴──────────┐  ┌─────────────────────┐  │   │
│  │  │ Polymarket  │  │    数据聚合器        │  │   本地市场连接器     │  │   │
│  │  │ Connector   │  │  - 价格标准化        │  │  - 订单提交         │  │   │
│  │  │ - REST API  │  │  - 深度合并          │  │  - 成交回报         │  │   │
│  │  │ - WebSocket │  │  - 时序对齐          │  │  - 余额查询         │  │   │
│  │  └─────────────┘  └─────────────────────┘  └─────────────────────┘  │   │
│  └─────────────────────────────────────────────────────────────────────┘   │
│                                                                             │
│  ┌─────────────────────────────────────────────────────────────────────┐   │
│  │                         存储层                                       │   │
│  │  ┌─────────────┐  ┌─────────────┐  ┌─────────────┐  ┌────────────┐  │   │
│  │  │ PostgreSQL  │  │   Redis     │  │ InfluxDB    │  │  本地文件   │  │   │
│  │  │ 配置/订单   │  │  实时缓存   │  │  时序数据   │  │   日志     │  │   │
│  │  └─────────────┘  └─────────────┘  └─────────────┘  └────────────┘  │   │
│  └─────────────────────────────────────────────────────────────────────┘   │
│                                                                             │
└─────────────────────────────────────────────────────────────────────────────┘
```

### 3.2 核心组件

| 组件 | 职责 | 技术选型 |
|------|------|---------|
| Polymarket Connector | 连接上游，获取行情 | Rust + tokio |
| 策略引擎 | 计算报价，生成订单 | Rust |
| 风控引擎 | 监控敞口，触发保护 | Rust |
| 本地市场连接器 | 提交订单，处理成交 | Rust |
| Web 管理后台 | 配置管理，监控 | React + TypeScript |
| 配置中心 | 策略参数管理 | etcd / Consul |

---

## 4. 核心模块设计

### 4.1 Topic 管理

```rust
/// Topic 配置 - 定义上游与本地市场的映射关系
struct TopicConfig {
    /// 唯一标识
    id: String,

    /// 上游市场信息
    upstream: UpstreamMarket {
        platform: "polymarket",
        market_id: "0x1234...",          // Polymarket condition ID
        token_ids: (yes_id, no_id),
    },

    /// 本地市场信息
    local: LocalMarket {
        market_id: "BTC_100K_2025",
        yes_token_id: 1,
        no_token_id: 2,
    },

    /// 做市策略
    strategy: StrategyConfig,

    /// 风控参数
    risk: RiskConfig,

    /// 状态
    status: TopicStatus,  // Active / Paused / Stopped
}
```

#### Topic 生命周期

```
┌──────────┐    创建     ┌──────────┐    启动     ┌──────────┐
│  Draft   │ ─────────→ │  Ready   │ ─────────→ │  Active  │
└──────────┘            └──────────┘            └────┬─────┘
                                                     │
                        ┌────────────────────────────┤
                        │                            │
                        ▼                            ▼
                 ┌──────────┐                 ┌──────────┐
                 │  Paused  │ ←─────────────→ │ 继续运行  │
                 └──────────┘     恢复         └──────────┘
                        │
                        ▼
                 ┌──────────┐    市场结算    ┌──────────┐
                 │  Stopped │ ─────────────→ │ Settled  │
                 └──────────┘               └──────────┘
```

### 4.2 价格同步模块

```rust
/// 上游价格数据
struct UpstreamQuote {
    market_id: String,
    timestamp: u64,

    /// YES token 订单簿
    yes_bids: Vec<(Decimal, Decimal)>,  // (price, size)
    yes_asks: Vec<(Decimal, Decimal)>,

    /// NO token 订单簿
    no_bids: Vec<(Decimal, Decimal)>,
    no_asks: Vec<(Decimal, Decimal)>,

    /// 聚合数据
    yes_mid_price: Decimal,
    no_mid_price: Decimal,
    yes_spread: Decimal,
    no_spread: Decimal,
}

/// 价格同步器
impl PriceSyncer {
    /// WebSocket 实时订阅
    async fn subscribe(&self, market_ids: Vec<String>) {
        // 订阅 Polymarket WebSocket
        // wss://ws-subscriptions-clob.polymarket.com/ws/market
    }

    /// REST API 轮询 (备用)
    async fn poll(&self, market_id: &str) -> UpstreamQuote {
        // GET https://clob.polymarket.com/book?token_id=xxx
    }

    /// 价格变动回调
    fn on_price_update(&self, quote: UpstreamQuote) {
        // 1. 更新本地缓存
        // 2. 触发策略重新计算
        // 3. 更新本地报价
    }
}
```

### 4.3 订单管理模块

```rust
/// 做市商在本地市场的订单
struct MakerOrder {
    id: OrderId,
    topic_id: String,
    token_id: TokenId,
    side: Side,
    price: Decimal,
    size: Decimal,
    filled: Decimal,
    status: OrderStatus,
    created_at: u64,
    updated_at: u64,
}

/// 订单管理器
impl OrderManager {
    /// 批量更新报价
    async fn update_quotes(&self, topic: &TopicConfig, quotes: LocalQuotes) {
        // 1. 取消现有订单
        self.cancel_all_orders(topic).await;

        // 2. 下新订单
        for quote in quotes.bids {
            self.place_order(topic, Side::Buy, quote.price, quote.size).await;
        }
        for quote in quotes.asks {
            self.place_order(topic, Side::Sell, quote.price, quote.size).await;
        }
    }

    /// 处理成交回报
    fn on_fill(&self, fill: Fill) {
        // 1. 更新订单状态
        // 2. 更新持仓
        // 3. 触发风控检查
        // 4. 可能需要在上游对冲
    }
}
```

---

## 5. 做市策略

### 5.1 基础镜像策略 (Mirror Strategy)

最简单的策略：直接复制上游价格，加上固定 spread。

```
上游行情:
  YES: bid=0.60, ask=0.62
  NO:  bid=0.38, ask=0.40

本地报价 (spread_buffer = 0.02):
  YES: bid=0.58 (-0.02), ask=0.64 (+0.02)
  NO:  bid=0.36 (-0.02), ask=0.42 (+0.02)

┌─────────────────────────────────────────────────────────────┐
│                                                             │
│  上游 YES:  ────[0.60]────[0.62]────                        │
│                  bid       ask                              │
│                                                             │
│  本地 YES:  ──[0.58]──────────────[0.64]──                  │
│               bid                  ask                      │
│               ↓                    ↓                        │
│            缓冲区                缓冲区                      │
│                                                             │
│  目的: 即使上游价格小幅波动，本地仍有利润空间                 │
│                                                             │
└─────────────────────────────────────────────────────────────┘
```

```rust
struct MirrorStrategy {
    /// 基础 spread 缓冲 (加在上游 spread 之上)
    spread_buffer: Decimal,  // e.g., 0.02

    /// 每档报价数量
    quote_size: Decimal,     // e.g., 100

    /// 报价档位数
    quote_levels: u32,       // e.g., 3

    /// 档位间距
    level_step: Decimal,     // e.g., 0.01
}

impl Strategy for MirrorStrategy {
    fn calculate_quotes(&self, upstream: &UpstreamQuote) -> LocalQuotes {
        let mut bids = vec![];
        let mut asks = vec![];

        // 基于上游 mid price
        let mid = upstream.yes_mid_price;
        let base_spread = self.spread_buffer + upstream.yes_spread / 2;

        for i in 0..self.quote_levels {
            let offset = Decimal::from(i) * self.level_step;

            bids.push(Quote {
                price: mid - base_spread - offset,
                size: self.quote_size,
            });

            asks.push(Quote {
                price: mid + base_spread + offset,
                size: self.quote_size,
            });
        }

        LocalQuotes { bids, asks }
    }
}
```

### 5.2 动态 Spread 策略 (Dynamic Spread)

根据市场条件动态调整 spread：

```rust
struct DynamicSpreadStrategy {
    /// 基础 spread
    base_spread: Decimal,

    /// 波动率敏感度
    volatility_factor: Decimal,

    /// 敞口敏感度
    inventory_factor: Decimal,

    /// 深度敏感度
    depth_factor: Decimal,
}

impl Strategy for DynamicSpreadStrategy {
    fn calculate_quotes(&self, ctx: &StrategyContext) -> LocalQuotes {
        // 1. 波动率调整: 波动越大，spread 越宽
        let vol_adjustment = ctx.volatility * self.volatility_factor;

        // 2. 库存调整: 敞口越大，spread 越宽
        let inv_adjustment = ctx.inventory.abs() * self.inventory_factor;

        // 3. 深度调整: 上游深度越浅，spread 越宽
        let depth_adjustment = (1.0 / ctx.upstream_depth) * self.depth_factor;

        let final_spread = self.base_spread
            + vol_adjustment
            + inv_adjustment
            + depth_adjustment;

        // 生成报价...
    }
}
```

```
动态 Spread 示意:

Spread
  ↑
  │                                    ╱
  │                               ╱───╱
  │                          ╱───╱
  │     正常区域         ╱───╱
  │  ────────────────────╱
  │    base_spread
  ├────────────────────────────────────→ 风险因子
  0      低风险                    高风险

风险因子 = f(波动率, 敞口, 上游深度, ...)
```

### 5.3 智能报价策略 (Smart Quote)

根据订单流预测调整报价位置：

```rust
struct SmartQuoteStrategy {
    /// 订单流不平衡阈值
    imbalance_threshold: Decimal,

    /// 价格偏移系数
    skew_factor: Decimal,
}

impl Strategy for SmartQuoteStrategy {
    fn calculate_quotes(&self, ctx: &StrategyContext) -> LocalQuotes {
        // 分析订单流: 买多还是卖多?
        let imbalance = ctx.recent_buy_volume - ctx.recent_sell_volume;

        // 如果买方多，提高卖价（因为预期价格上涨）
        // 如果卖方多，降低买价（因为预期价格下跌）
        let skew = if imbalance.abs() > self.imbalance_threshold {
            imbalance.signum() * self.skew_factor
        } else {
            Decimal::ZERO
        };

        // 应用偏移
        let adjusted_mid = ctx.upstream_mid + skew;

        // 生成报价...
    }
}
```

```
智能报价示意:

正常情况:
  bid ────── mid ────── ask
        对称分布

买方压力大时:
  bid ────── mid ──────────── ask
            └──→ 偏移 →──┘
        卖方报价提高，预期价格上涨

卖方压力大时:
  bid ──────────── mid ────── ask
  └──← 偏移 ←──┘
        买方报价降低，预期价格下跌
```

### 5.4 策略配置示例

```yaml
# config/strategies/btc_100k.yaml

topic_id: "BTC_100K_2025"

strategy:
  type: "dynamic_spread"

  # 基础参数
  base_spread: 0.02
  quote_size: 100
  quote_levels: 5
  level_step: 0.01

  # 动态调整
  volatility_factor: 0.5
  inventory_factor: 0.001
  depth_factor: 0.1

  # 更新频率
  update_interval_ms: 1000
  min_price_change: 0.005  # 价格变动超过 0.5% 才更新

risk:
  max_position: 10000       # 单边最大持仓
  max_loss_per_day: 1000    # 日最大亏损
  pause_on_volatility: 0.1  # 波动率超过 10% 暂停

hedge:
  enabled: true
  threshold: 5000           # 敞口超过 5000 开始对冲
  hedge_ratio: 0.8          # 对冲 80% 敞口
```

---

## 6. 风险控制

### 6.1 风控指标

```rust
struct RiskMetrics {
    // 持仓风险
    yes_position: Decimal,      // YES 持仓
    no_position: Decimal,       // NO 持仓
    net_position: Decimal,      // 净敞口 = YES - NO
    position_value: Decimal,    // 持仓价值

    // PnL
    realized_pnl: Decimal,      // 已实现盈亏
    unrealized_pnl: Decimal,    // 未实现盈亏
    total_pnl: Decimal,         // 总盈亏

    // 市场风险
    volatility: Decimal,        // 波动率
    price_gap: Decimal,         // 价格跳空

    // 运营指标
    fill_rate: Decimal,         // 成交率
    spread_capture: Decimal,    // 价差捕获率
}
```

### 6.2 风控规则

```rust
enum RiskRule {
    /// 最大持仓限制
    MaxPosition {
        limit: Decimal,
        action: RiskAction,  // Reduce / Pause / Stop
    },

    /// 日最大亏损
    MaxDailyLoss {
        limit: Decimal,
        action: RiskAction,
    },

    /// 波动率熔断
    VolatilityCircuitBreaker {
        threshold: Decimal,
        cooldown_seconds: u64,
    },

    /// 价格异常检测
    PriceAnomalyDetection {
        max_deviation: Decimal,  // 与历史均价的最大偏离
        lookback_seconds: u64,
    },

    /// 上游连接检测
    UpstreamHealthCheck {
        max_latency_ms: u64,
        max_stale_seconds: u64,
    },
}
```

### 6.3 风控动作

```
┌─────────────────────────────────────────────────────────────┐
│                        风控动作层级                          │
├─────────────────────────────────────────────────────────────┤
│                                                             │
│  Level 0: 正常运行                                          │
│  ─────────────────                                          │
│  所有策略正常执行                                            │
│                                                             │
│           │ 触发 Level 1 条件                               │
│           ▼                                                 │
│  Level 1: 警告 (Warning)                                    │
│  ─────────────────                                          │
│  - 发送告警通知                                              │
│  - 扩大 spread                                              │
│  - 减少报价数量                                              │
│                                                             │
│           │ 触发 Level 2 条件                               │
│           ▼                                                 │
│  Level 2: 减仓 (Reduce)                                     │
│  ─────────────────                                          │
│  - 只减仓不加仓                                              │
│  - 在上游开始对冲                                            │
│  - 单边报价 (只报有利于减仓的方向)                            │
│                                                             │
│           │ 触发 Level 3 条件                               │
│           ▼                                                 │
│  Level 3: 暂停 (Pause)                                      │
│  ─────────────────                                          │
│  - 撤销所有挂单                                              │
│  - 停止新报价                                                │
│  - 等待人工介入或自动恢复                                    │
│                                                             │
│           │ 触发 Level 4 条件                               │
│           ▼                                                 │
│  Level 4: 停止 (Stop)                                       │
│  ─────────────────                                          │
│  - 完全停止该 topic                                         │
│  - 需要人工确认才能恢复                                      │
│  - 可能需要手动平仓                                          │
│                                                             │
└─────────────────────────────────────────────────────────────┘
```

### 6.4 对冲策略

当本地累积大量敞口时，需要在上游对冲：

```rust
struct HedgeConfig {
    /// 是否启用对冲
    enabled: bool,

    /// 触发对冲的敞口阈值
    threshold: Decimal,

    /// 对冲比例
    hedge_ratio: Decimal,

    /// 对冲方式
    hedge_mode: HedgeMode,
}

enum HedgeMode {
    /// 市价对冲 - 快速但成本高
    Market,

    /// 限价对冲 - 成本低但可能不成交
    Limit { spread: Decimal },

    /// TWAP - 分批对冲，减少冲击
    Twap { duration_seconds: u64, slices: u32 },
}
```

```
对冲流程:

1. 本地用户持续买入 YES
   ┌─────────────────────────────────────────┐
   │ 本地市场                                │
   │ 用户买入 1000 YES @ 0.60               │
   │ 做市商卖出 1000 YES → 持有 -1000 YES   │
   │                       (即持有 1000 NO)  │
   └─────────────────────────────────────────┘

2. 敞口累积到阈值，触发对冲
   ┌─────────────────────────────────────────┐
   │ 风控检测: 敞口 1000 > 阈值 500          │
   │ 触发对冲: 对冲 80% = 800               │
   └─────────────────────────────────────────┘

3. 在上游执行对冲
   ┌─────────────────────────────────────────┐
   │ 上游市场 (Polymarket)                   │
   │ 买入 800 YES @ 市价                     │
   │ → 锁定本地卖出的风险                    │
   └─────────────────────────────────────────┘

4. 最终状态
   ┌─────────────────────────────────────────┐
   │ 本地持仓: -1000 YES (卖出给用户)        │
   │ 上游持仓: +800 YES  (对冲)              │
   │ 净敞口:   -200 YES  (剩余风险)          │
   └─────────────────────────────────────────┘
```

---

## 7. 运营配置

### 7.1 Web 管理后台功能

```
┌─────────────────────────────────────────────────────────────────────────────┐
│                           做市管理后台                                       │
├─────────────────────────────────────────────────────────────────────────────┤
│                                                                             │
│  ┌───────────────────────────────────────────────────────────────────────┐ │
│  │ Dashboard                                                             │ │
│  │ ┌─────────────┐ ┌─────────────┐ ┌─────────────┐ ┌─────────────────┐  │ │
│  │ │ 活跃 Topic  │ │ 今日 PnL    │ │ 总敞口      │ │ 系统状态        │  │ │
│  │ │    12      │ │   +$523    │ │  $45,230   │ │  ● 正常         │  │ │
│  │ └─────────────┘ └─────────────┘ └─────────────┘ └─────────────────┘  │ │
│  └───────────────────────────────────────────────────────────────────────┘ │
│                                                                             │
│  ┌───────────────────────────────────────────────────────────────────────┐ │
│  │ Topic 列表                                                  [+ 新增]  │ │
│  │ ┌─────────────────────────────────────────────────────────────────┐  │ │
│  │ │ ID          │ 名称           │ 状态    │ PnL    │ 敞口   │ 操作 │  │ │
│  │ ├─────────────┼───────────────┼─────────┼────────┼────────┼──────┤  │ │
│  │ │ BTC_100K    │ BTC $100K     │ ● 运行  │ +$123  │ $5,230 │ ⚙ ⏸ │  │ │
│  │ │ ETH_10K     │ ETH $10K      │ ● 运行  │ +$89   │ $3,100 │ ⚙ ⏸ │  │ │
│  │ │ ELECTION    │ 2024 选举     │ ○ 暂停  │ -$45   │ $1,200 │ ⚙ ▶ │  │ │
│  │ └─────────────────────────────────────────────────────────────────┘  │ │
│  └───────────────────────────────────────────────────────────────────────┘ │
│                                                                             │
│  ┌───────────────────────────────────────────────────────────────────────┐ │
│  │ 实时行情 - BTC_100K                                                   │ │
│  │                                                                       │ │
│  │   上游 (Polymarket)              本地市场                             │ │
│  │   YES: 0.60 / 0.62              YES: 0.58 / 0.64                     │ │
│  │   NO:  0.38 / 0.40              NO:  0.36 / 0.42                     │ │
│  │                                                                       │ │
│  │   [价格走势图]                   [成交记录]                           │ │
│  │                                                                       │ │
│  └───────────────────────────────────────────────────────────────────────┘ │
│                                                                             │
└─────────────────────────────────────────────────────────────────────────────┘
```

### 7.2 Topic 快速创建流程

```
┌─────────────────────────────────────────────────────────────────────────────┐
│                        从 Polymarket 导入 Topic                              │
├─────────────────────────────────────────────────────────────────────────────┤
│                                                                             │
│  Step 1: 搜索上游市场                                                        │
│  ┌───────────────────────────────────────────────────────────────────────┐ │
│  │ 🔍 搜索 Polymarket 市场: [Bitcoin                              ] [搜索] │ │
│  │                                                                       │ │
│  │ 搜索结果:                                                             │ │
│  │ ┌─────────────────────────────────────────────────────────────────┐  │ │
│  │ │ ☐ Will Bitcoin reach $100K in 2025?    Vol: $2.3M   YES: 0.62  │  │ │
│  │ │ ☐ Will Bitcoin reach $150K in 2025?    Vol: $890K   YES: 0.23  │  │ │
│  │ │ ☑ Will Bitcoin ETF be approved?        Vol: $5.1M   YES: 0.78  │  │ │
│  │ └─────────────────────────────────────────────────────────────────┘  │ │
│  └───────────────────────────────────────────────────────────────────────┘ │
│                                                                             │
│  Step 2: 配置本地市场                                                        │
│  ┌───────────────────────────────────────────────────────────────────────┐ │
│  │ 本地市场 ID:   [BTC_ETF_2024        ]                                 │ │
│  │ 显示名称:      [比特币 ETF 是否通过  ]                                 │ │
│  │ 结算时间:      [2024-12-31          ]                                 │ │
│  └───────────────────────────────────────────────────────────────────────┘ │
│                                                                             │
│  Step 3: 选择做市策略                                                        │
│  ┌───────────────────────────────────────────────────────────────────────┐ │
│  │ ◉ 基础镜像策略 (推荐新手)                                              │ │
│  │   固定 spread，简单可靠                                               │ │
│  │                                                                       │ │
│  │ ○ 动态 Spread 策略                                                    │ │
│  │   根据波动率、敞口自动调整                                             │ │
│  │                                                                       │ │
│  │ ○ 自定义策略                                                          │ │
│  │   上传自定义策略脚本                                                   │ │
│  └───────────────────────────────────────────────────────────────────────┘ │
│                                                                             │
│  Step 4: 设置风控参数                                                        │
│  ┌───────────────────────────────────────────────────────────────────────┐ │
│  │ 最大敞口:      [$10,000            ]                                  │ │
│  │ 日亏损上限:    [$1,000             ]                                  │ │
│  │ 启用对冲:      [☑]  阈值: [$5,000  ]                                  │ │
│  └───────────────────────────────────────────────────────────────────────┘ │
│                                                                             │
│                              [取消]  [创建并启动]                            │
│                                                                             │
└─────────────────────────────────────────────────────────────────────────────┘
```

### 7.3 监控告警配置

```yaml
# config/alerts.yaml

alerts:
  # 敞口告警
  - name: "high_exposure"
    condition: "net_position > 8000"
    severity: "warning"
    channels: ["slack", "email"]
    message: "Topic {topic_id} 敞口过高: {net_position}"

  # 亏损告警
  - name: "daily_loss"
    condition: "daily_pnl < -500"
    severity: "critical"
    channels: ["slack", "sms", "pagerduty"]
    message: "Topic {topic_id} 日亏损超限: {daily_pnl}"

  # 上游断连告警
  - name: "upstream_disconnect"
    condition: "upstream_latency > 5000 OR upstream_stale > 30"
    severity: "critical"
    channels: ["slack", "sms"]
    message: "上游连接异常，已暂停所有 Topic"
    auto_action: "pause_all"

  # 价格异常告警
  - name: "price_anomaly"
    condition: "price_deviation > 0.15"
    severity: "warning"
    channels: ["slack"]
    message: "Topic {topic_id} 价格偏离过大: {price_deviation}"

channels:
  slack:
    webhook: "https://hooks.slack.com/services/xxx"
  email:
    smtp_host: "smtp.example.com"
    recipients: ["ops@example.com"]
  sms:
    provider: "twilio"
    phones: ["+1234567890"]
```

---

## 8. 数据流设计

### 8.1 实时数据流

```
┌─────────────────────────────────────────────────────────────────────────────┐
│                              实时数据流                                      │
├─────────────────────────────────────────────────────────────────────────────┤
│                                                                             │
│  Polymarket                                                                 │
│  WebSocket ──────┐                                                          │
│                  │                                                          │
│                  ▼                                                          │
│  ┌─────────────────────────────┐                                           │
│  │     价格数据接收器           │                                           │
│  │   (每条消息 < 10ms 处理)    │                                           │
│  └──────────────┬──────────────┘                                           │
│                 │                                                           │
│                 ▼                                                           │
│  ┌─────────────────────────────┐                                           │
│  │      数据标准化/验证         │                                           │
│  │  - 格式转换                 │                                           │
│  │  - 异常检测                 │                                           │
│  │  - 时间戳对齐               │                                           │
│  └──────────────┬──────────────┘                                           │
│                 │                                                           │
│        ┌────────┴────────┐                                                 │
│        ▼                 ▼                                                 │
│  ┌───────────┐    ┌───────────┐                                            │
│  │ Redis     │    │ 策略引擎   │                                            │
│  │ 实时缓存   │    │ 计算报价   │                                            │
│  └───────────┘    └─────┬─────┘                                            │
│                         │                                                   │
│                         ▼                                                   │
│                  ┌───────────┐                                              │
│                  │ 风控检查   │                                              │
│                  └─────┬─────┘                                              │
│                        │                                                    │
│                        ▼                                                    │
│                  ┌───────────┐                                              │
│                  │ 订单管理   │                                              │
│                  │ - 撤单     │                                              │
│                  │ - 下单     │                                              │
│                  └─────┬─────┘                                              │
│                        │                                                    │
│                        ▼                                                    │
│                   本地交易所                                                 │
│                                                                             │
└─────────────────────────────────────────────────────────────────────────────┘

延迟预算:
  - 上游 → 接收: ~50ms (网络)
  - 接收 → 处理: <10ms
  - 处理 → 下单: <20ms
  - 下单 → 确认: <50ms
  ─────────────────────
  端到端: < 130ms
```

### 8.2 成交处理流

```
┌─────────────────────────────────────────────────────────────────────────────┐
│                              成交处理流                                      │
├─────────────────────────────────────────────────────────────────────────────┤
│                                                                             │
│  本地交易所                                                                  │
│  成交回报 ──────┐                                                           │
│                 │                                                           │
│                 ▼                                                           │
│  ┌─────────────────────────────┐                                           │
│  │       成交处理器             │                                           │
│  │  - 更新订单状态              │                                           │
│  │  - 计算成交均价              │                                           │
│  └──────────────┬──────────────┘                                           │
│                 │                                                           │
│        ┌────────┴────────┐                                                 │
│        ▼                 ▼                                                 │
│  ┌───────────┐    ┌───────────┐                                            │
│  │ 持仓更新   │    │ PnL 计算  │                                            │
│  └─────┬─────┘    └─────┬─────┘                                            │
│        │                │                                                   │
│        ▼                ▼                                                   │
│  ┌─────────────────────────────┐                                           │
│  │        风控检查              │                                           │
│  │  - 敞口是否超限?             │                                           │
│  │  - 是否需要对冲?             │                                           │
│  │  - 是否触发告警?             │                                           │
│  └──────────────┬──────────────┘                                           │
│                 │                                                           │
│        ┌────────┼────────┐                                                 │
│        ▼        ▼        ▼                                                 │
│  ┌─────────┐ ┌─────┐ ┌─────────┐                                           │
│  │ 继续做市 │ │ 对冲 │ │ 触发告警 │                                           │
│  └─────────┘ └─────┘ └─────────┘                                           │
│                 │                                                           │
│                 ▼                                                           │
│           上游交易所                                                         │
│           (对冲订单)                                                         │
│                                                                             │
└─────────────────────────────────────────────────────────────────────────────┘
```

---

## 9. API 设计

### 9.1 内部 API (策略引擎)

```rust
/// Topic 管理 API
trait TopicService {
    /// 创建 Topic
    async fn create_topic(&self, config: TopicConfig) -> Result<Topic>;

    /// 启动/暂停/停止 Topic
    async fn update_status(&self, topic_id: &str, status: TopicStatus) -> Result<()>;

    /// 更新策略配置 (热更新)
    async fn update_strategy(&self, topic_id: &str, strategy: StrategyConfig) -> Result<()>;

    /// 获取 Topic 状态
    async fn get_topic(&self, topic_id: &str) -> Result<TopicState>;

    /// 列出所有 Topic
    async fn list_topics(&self) -> Result<Vec<TopicSummary>>;
}

/// 风控 API
trait RiskService {
    /// 获取风控指标
    async fn get_metrics(&self, topic_id: &str) -> Result<RiskMetrics>;

    /// 手动触发风控动作
    async fn trigger_action(&self, topic_id: &str, action: RiskAction) -> Result<()>;

    /// 更新风控参数
    async fn update_risk_config(&self, topic_id: &str, config: RiskConfig) -> Result<()>;
}

/// 报表 API
trait ReportService {
    /// PnL 报表
    async fn get_pnl_report(&self, query: PnlQuery) -> Result<PnlReport>;

    /// 交易历史
    async fn get_trades(&self, query: TradeQuery) -> Result<Vec<Trade>>;

    /// 持仓报表
    async fn get_positions(&self) -> Result<Vec<Position>>;
}
```

### 9.2 管理后台 REST API

```yaml
openapi: 3.0.0
info:
  title: 做市管理 API
  version: 1.0.0

paths:
  /api/topics:
    get:
      summary: 列出所有 Topic
      responses:
        200:
          content:
            application/json:
              schema:
                type: array
                items:
                  $ref: '#/components/schemas/TopicSummary'
    post:
      summary: 创建 Topic
      requestBody:
        content:
          application/json:
            schema:
              $ref: '#/components/schemas/CreateTopicRequest'

  /api/topics/{id}:
    get:
      summary: 获取 Topic 详情
    put:
      summary: 更新 Topic 配置
    delete:
      summary: 删除 Topic

  /api/topics/{id}/status:
    post:
      summary: 更新 Topic 状态
      requestBody:
        content:
          application/json:
            schema:
              type: object
              properties:
                status:
                  enum: [active, paused, stopped]

  /api/topics/{id}/metrics:
    get:
      summary: 获取实时指标

  /api/upstream/search:
    get:
      summary: 搜索上游市场
      parameters:
        - name: q
          in: query
          schema:
            type: string

  /api/reports/pnl:
    get:
      summary: PnL 报表
      parameters:
        - name: start_date
        - name: end_date
        - name: topic_id
```

---

## 10. 部署方案

### 10.1 架构部署图

```
┌─────────────────────────────────────────────────────────────────────────────┐
│                              生产环境部署                                    │
├─────────────────────────────────────────────────────────────────────────────┤
│                                                                             │
│  ┌─────────────────────────────────────────────────────────────────────┐   │
│  │                         Kubernetes Cluster                          │   │
│  │                                                                     │   │
│  │   ┌─────────────┐  ┌─────────────┐  ┌─────────────┐                │   │
│  │   │ MM-Core-1   │  │ MM-Core-2   │  │ MM-Core-3   │  做市核心      │   │
│  │   │ (active)    │  │ (standby)   │  │ (standby)   │  高可用部署    │   │
│  │   └──────┬──────┘  └─────────────┘  └─────────────┘                │   │
│  │          │                                                          │   │
│  │   ┌──────┴──────────────────────────────────────┐                  │   │
│  │   │                 Redis Cluster                │  实时数据       │   │
│  │   │              (3 master + 3 replica)          │                  │   │
│  │   └──────────────────────────────────────────────┘                  │   │
│  │                                                                     │   │
│  │   ┌─────────────┐  ┌─────────────┐                                 │   │
│  │   │ Web-API-1   │  │ Web-API-2   │  管理后台 API                   │   │
│  │   └──────┬──────┘  └──────┬──────┘                                 │   │
│  │          └────────┬───────┘                                        │   │
│  │                   │                                                 │   │
│  │   ┌───────────────┴───────────────┐                                │   │
│  │   │         Ingress / LB          │                                │   │
│  │   └───────────────────────────────┘                                │   │
│  │                                                                     │   │
│  └─────────────────────────────────────────────────────────────────────┘   │
│                                                                             │
│  ┌─────────────────┐  ┌─────────────────┐  ┌─────────────────┐            │
│  │ PostgreSQL      │  │ InfluxDB        │  │ Grafana         │            │
│  │ (配置/订单)     │  │ (时序数据)      │  │ (监控面板)      │            │
│  └─────────────────┘  └─────────────────┘  └─────────────────┘            │
│                                                                             │
└─────────────────────────────────────────────────────────────────────────────┘
```

### 10.2 高可用设计

```
故障转移流程:

正常状态:
  MM-Core-1 (Active) ──→ 处理所有做市逻辑
  MM-Core-2 (Standby) ─→ 热备，实时同步状态
  MM-Core-3 (Standby) ─→ 热备，实时同步状态

故障发生:
  1. MM-Core-1 心跳超时 (3秒无响应)
  2. Leader 选举 (基于 etcd)
  3. MM-Core-2 成为新 Active
  4. 恢复做市 (< 5秒 RTO)

┌─────────────────────────────────────────────────────────────┐
│                                                             │
│  时间线:                                                     │
│  ─────────────────────────────────────────────────────────  │
│  0s        3s         5s                                    │
│  │         │          │                                     │
│  ▼         ▼          ▼                                     │
│  故障发生   检测到故障   新节点接管                           │
│            Leader选举   恢复做市                             │
│                                                             │
│  RTO (恢复时间目标): < 5秒                                   │
│  RPO (数据丢失目标): 0 (Redis 持久化)                        │
│                                                             │
└─────────────────────────────────────────────────────────────┘
```

### 10.3 监控指标

```yaml
# Prometheus 监控指标

# 业务指标
mm_topic_active_count                    # 活跃 Topic 数量
mm_pnl_total{topic_id}                   # 总 PnL
mm_position_net{topic_id}                # 净敞口
mm_order_count{topic_id, side}           # 挂单数量
mm_trade_count{topic_id}                 # 成交数量
mm_trade_volume{topic_id}                # 成交金额

# 延迟指标
mm_upstream_latency_ms                   # 上游延迟
mm_quote_update_latency_ms               # 报价更新延迟
mm_order_submit_latency_ms               # 下单延迟

# 系统指标
mm_upstream_connection_status            # 上游连接状态
mm_error_count{type}                     # 错误计数
mm_queue_depth                           # 消息队列深度
```

---

## 附录

### A. Polymarket API 参考

```
REST API:
  Base URL: https://clob.polymarket.com

  GET /book?token_id={id}           # 获取订单簿
  GET /markets                       # 获取市场列表
  GET /trades?market={id}            # 获取成交记录

WebSocket:
  URL: wss://ws-subscriptions-clob.polymarket.com/ws/market

  订阅消息:
  {
    "type": "subscribe",
    "channel": "market",
    "markets": ["0x1234..."]
  }

  行情推送:
  {
    "type": "book",
    "market": "0x1234...",
    "bids": [[price, size], ...],
    "asks": [[price, size], ...]
  }
```

### B. 术语表

| 术语 | 英文 | 说明 |
|------|------|------|
| 做市 | Market Making | 持续提供买卖报价，赚取价差 |
| 价差 | Spread | 买价和卖价之间的差距 |
| 敞口 | Exposure | 持有的风险头寸 |
| 对冲 | Hedge | 通过反向操作降低风险 |
| 镜像 | Mirror | 复制上游市场的价格/行为 |
| 熔断 | Circuit Breaker | 异常情况下自动停止交易 |

### C. 参考资料

1. Polymarket CLOB 文档: https://docs.polymarket.com
2. 做市理论: Avellaneda-Stoikov Model
3. 高频交易系统设计: Trading and Exchanges by Larry Harris
