## 什么是 Web3 即时通讯？

消息不经过公司服务器，而是通过点对点网络传递：没有谁能独占整段历史，也没有谁能在路上读取或删除它。

钱包就在同一个应用里，因为消息背后的身份就是持有资金的那把密钥。服务器上没有账号：密钥对本身就是账号。

[完整文档](en/web3im.md)
[Status](https://status.im)

## 什么是 Status 网络？

Status 是一组开源程序——Status 应用、`status-go` 引擎和 Waku 传输层——组成的同一个网络。节点通过启动列表互相发现，并交换封装的讯息；聊天和钱包都走这张网。

Stauri 构建与 Status 相同的引擎——官方 `status-go`——不做任何修改。引擎在启动时读取一次资料列表并常驻内存；Stauri 需要在不重启应用的情况下读取另一张网络的列表，因此加入了一个关闭该列表的函数。

这一改动已提交上游并在 [status-im/status-go#8106](https://github.com/status-im/status-go/pull/8106) 中被接受：两个文件、约四十行，不涉及加密或密钥——被关闭的列表保存的是资料名称和设置，而不是秘密。分叉与本地补丁已删除；Stauri 构建的是原版 `status-go`。

没有它，切换网络会要求重启应用。

[架构](en/architecture.md)

## 如何注册 ENS 名称？

ENS 是地址的可读名称：别人看到 `yourname.eth` 而不是一长串字符，并可以向它付款。

在 Status 注册器中注册 `<name>.stateofus.eth`：费用以 STT（Sepolia）/ SNT（mainnet）支付，gas 用同一网络的 ETH 支付。

需要安装 ENS 插件：Stauri → dApps → Examples，点击 ENS，然后「安装插件」。或直接输入地址：https://github.com/magnus-redkin/stauri-dapp-ens

钱包里需要有什么：

| 什么 | 多少 | 用途 |
|---|---|---|
| SNT（Ethereum 上的 ERC-20） | ≥ 10 SNT | 名称押金，交给注册器 |
| ETH（EVM） | ≥ 0.001 ETH | gas；按当前价格 0.0001 也够 |

10 SNT（约 6 美分）一年后可以取回。

获取 SNT 的三种方式：

1. 从交易所提现。买入 SNT，并通过 Ethereum（ERC-20）提到 Wallet/Receive 中的地址。注意：其他网络（BNB Chain）上也有「SNT」——需要的是 Ethereum mainnet。
2. 在应用内兑换。如果有 ETH，打开 Swap 标签页（仅 mainnet）：ETH → SNT。
3. 由朋友转账——10 SNT 加上给他的 gas。

三次确认——名称就是你的了。

为什么买 SNT 需要 ETH，而只有 USDT 不够？

例如 Telegram 钱包可以在没有 ETH 的情况下把 USDT 换成 ETH，而基于 Ethereum 的 Status 不能。原因很简单：Telegram 钱包是托管式的，兑换发生在它的内部账本里，不涉及区块链——所以没有 gas。Stauri 是非托管式的：密钥在你手里，每一步操作都是真实的 Ethereum 交易，网络要收 gas。这就是掌握控制权的代价：没有人能冻结或取消你的交易，也没有人能替你付这笔钱。

`.eth` 名称——在同一插件中选择名称类型：`.eth`，如果空闲，约 5 美元。（书写时因注册器的某些故障暂不可用。）

[ENS](https://ens.domains)

## 如何同步设备？

同步是把资料（连同密钥和历史记录）从一个设备迁移到另一个设备。两台设备必须在同一个局域网内，例如同一个 Wi-Fi。

1. 在已有资料的设备上打开 **资料**，按**「同步码」**。Stauri 会显示一串短数字码并等待——不要关闭窗口。
2. 在第二台设备上，于登录界面选择**「恢复或同步」**，再选**「从另一台设备同步」**。
3. 输入第一台设备上的码。
4. 等待完成提示：资料会出现在资料列表中，用与旧设备相同的 PIN 或密码登录。

码是一次性的，只保留几分钟：过期了就再按一次「同步码」。如果两台设备互相看不到，请确认它们在同一个子网内，且第一台设备没有连在 Wi-Fi 访客网络上。

[认证与同步](en/auth_and_sync.md)

## 下载

最新版本在发布页。其中有 Linux 的 AppImage、Android 的 APK 和 Windows 安装程序。

![QR code](/docs/stauri_qr.png)

用手机相机对准二维码，即可打开同一页面。

[下载最新版本](https://github.com/magnus-redkin/stauri-app/releases/latest)

## 已完成与计划

目前可用的功能与下一步计划。列表刻意简短：只列决定产品的项。

**已完成**

- 资料：创建、PIN、登录、助记词、显示名称。
- 聊天、频道、联系人、评论。
- 钱包：资产、发送、接收、兑换；ENS 名称。
- Market、Notes、ENS 作为插件；外部信息源；独立窗口中的 dApp，带 `window.ethereum`、签名和交易。
- 五种主题、四种语言。
- Android 与 Windows 构建；免重启切换网络。

**计划**

- iOS 与 macOS 构建。
- 从 ENS 插件续期名称与设置记录。
- 法币购买加密货币（目前为占位）。
- 插件发送消息，以及插件界面内的 EIP-1193 提供者。
- 交易历史、NFT、跨链桥。
- Keycard、推送通知。

[计划与架构](en/architecture.md)
