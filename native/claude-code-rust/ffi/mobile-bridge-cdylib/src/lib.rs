use std::path::PathBuf;

#[no_mangle]
pub extern "system" fn Java_com_yuhangdo_rustagent_runtime_RustEmbeddedRuntimeBridge_nativeEnsureServerStarted(
    mut env: jni::JNIEnv,
    _class: jni::objects::JClass,
    app_storage_dir: jni::objects::JString,
) -> jni::sys::jint {
    let workspace_root = env
        .get_string(&app_storage_dir)
        .map(|value| value.to_string_lossy().into_owned())
        .map(PathBuf::from);

    match workspace_root
        .map_err(|error| error.to_string())
        .and_then(|root| {
            claude_code_rs::mobile_bridge::ensure_mobile_bridge_server_started(root)
                .map_err(|error| error.to_string())
        }) {
        Ok(port) => port as jni::sys::jint,
        Err(error) => {
            let _ = env.throw_new("java/lang/IllegalStateException", error);
            0
        }
    }
}
