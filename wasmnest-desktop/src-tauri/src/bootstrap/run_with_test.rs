//! `run_with` 的插件目录注入测试 —— 通用 runtime crate 的可注入装配契约
//!
//! 行为契约：
//! - 任意路径写进 `WASMNEST_PLUGINS_DIR`，启动流程据此解析插件目录（唯一读取点）；
//! - 重复调用覆盖旧值（同一进程内多次装配以最后一次为准）；
//! - 空路径必须显性失败：宿主会把空字符串当作「未设置」而回退到内置插件目录，
//!   静默回退会让调用方以为自己的目录生效了。
//! - 用户安装目录（`WASMNEST_USER_PLUGINS_DIR`）同理：显式覆盖优先，空值等同未设置，
//!   未设置时回退 `app_data_dir/<dev?plugins-dev:plugins>`（dev 与安装版隔离）。
//!
//! 测试串行化：环境变量是进程级全局状态，用互斥锁把本模块的用例串起来，并在
//! 每个用例结束后还原原值，避免影响同二进制里的其它用例。

#[cfg(test)]
mod tests {
    use crate::bootstrap::run::{
        apply_plugins_dir_env, resolve_user_plugins_dir, PLUGINS_DIR_ENV, USER_PLUGINS_DIR_ENV,
    };
    use std::ffi::OsString;
    use std::path::{Path, PathBuf};
    use std::sync::Mutex;

    static ENV_LOCK: Mutex<()> = Mutex::new(());

    /// 在锁保护下临时改写环境变量，结束后还原
    fn with_env_lock<T>(f: impl FnOnce() -> T) -> T {
        let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let previous_plugins: Option<OsString> = std::env::var_os(PLUGINS_DIR_ENV);
        let previous_user: Option<OsString> = std::env::var_os(USER_PLUGINS_DIR_ENV);
        let result = f();
        restore(PLUGINS_DIR_ENV, previous_plugins);
        restore(USER_PLUGINS_DIR_ENV, previous_user);
        result
    }

    fn restore(var: &str, previous: Option<OsString>) {
        match previous {
            Some(value) => std::env::set_var(var, value),
            None => std::env::remove_var(var),
        }
    }

    #[test]
    fn writes_plugins_dir_to_env_var() {
        with_env_lock(|| {
            std::env::remove_var(PLUGINS_DIR_ENV);
            let dir = PathBuf::from("/tmp/wasmnest-run-with/plugins");

            let applied = apply_plugins_dir_env(dir.clone());

            assert_eq!(applied, dir, "返回写入的目录供调用方记录来源");
            assert_eq!(
                std::env::var_os(PLUGINS_DIR_ENV),
                Some(dir.into_os_string()),
                "启动流程只从 {PLUGINS_DIR_ENV} 读取插件目录"
            );
        });
    }

    #[test]
    fn overwrites_previous_value() {
        with_env_lock(|| {
            std::env::set_var(PLUGINS_DIR_ENV, "/tmp/wasmnest-run-with/stale");

            apply_plugins_dir_env("/tmp/wasmnest-run-with/fresh");

            assert_eq!(
                std::env::var(PLUGINS_DIR_ENV).as_deref(),
                Ok("/tmp/wasmnest-run-with/fresh"),
                "同进程重复装配以最后一次为准"
            );
        });
    }

    #[test]
    #[should_panic(expected = "plugins_dir 不能为空")]
    fn rejects_empty_path() {
        with_env_lock(|| {
            std::env::remove_var(PLUGINS_DIR_ENV);
            apply_plugins_dir_env(PathBuf::new());
        });
    }

    /// 未设置覆盖时，dev 构建必须落到与安装版不同的子目录。
    ///
    /// 这是「dev 运行旧副本」缺陷的回归锁：dev 与安装版共用 `identifier`，
    /// 若两者共用 `plugins` 子目录，安装版 zip 装出的高版本副本会顶替 dev 内置产物。
    #[test]
    fn user_plugins_dir_defaults_to_dev_isolated_subdir() {
        with_env_lock(|| {
            std::env::remove_var(USER_PLUGINS_DIR_ENV);
            let app_data = Path::new("/tmp/wasmnest-run-with/app-data");

            let resolved = resolve_user_plugins_dir(app_data);

            let expected_subdir = if tauri::is_dev() { "plugins-dev" } else { "plugins" };
            assert_eq!(
                resolved,
                app_data.join(expected_subdir),
                "dev 构建必须与安装版隔离用户安装目录（is_dev={}）",
                tauri::is_dev()
            );
        });
    }

    /// 显式覆盖优先，且空值等同「未设置」——不能把空路径当成有效目录。
    #[test]
    fn user_plugins_dir_env_override_wins_and_blank_is_ignored() {
        with_env_lock(|| {
            let app_data = Path::new("/tmp/wasmnest-run-with/app-data");
            let remote = Path::new("/tmp/wasmnest-run-with/remote-user-plugins");

            std::env::set_var(USER_PLUGINS_DIR_ENV, remote);
            assert_eq!(
                resolve_user_plugins_dir(app_data),
                remote,
                "显式覆盖必须优先于默认子目录"
            );

            // 空白字符串必须回退默认，不能解析成当前工作目录之类的意外落点
            std::env::set_var(USER_PLUGINS_DIR_ENV, "   ");
            let fallback = resolve_user_plugins_dir(app_data);
            assert!(
                fallback.starts_with(app_data),
                "空白覆盖必须回退 app_data_dir 下的默认子目录，实际 {fallback:?}"
            );
        });
    }
}
