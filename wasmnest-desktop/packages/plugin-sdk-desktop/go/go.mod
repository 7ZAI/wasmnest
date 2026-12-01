// WasmNest 插件 SDK——Go 壳（issue #21「应用后端 Go 语言支持」Phase 1）
//
// 平台仓子目录模块：应用 Go 工程按 module path + semver tag 取用（子目录 tag
// 形如 wasmnest-desktop/packages/plugin-sdk-desktop/go/v0.0.3），不再经 replace
// 指本地源码。绑定生成物 gen/ 与 SDK 壳 sdk/ 之外，本模块不含手工维护的契约内容——
// 契约真源在能力仓 WIT（经 compose-wit.mjs 拼装到 ../rust/wit/），重生成见
// tools/gen-bindings.mjs。
module github.com/7ZAI/wasmnest/wasmnest-desktop/packages/plugin-sdk-desktop/go

go 1.27.3

require go.bytecodealliance.org/cm v0.3.0
