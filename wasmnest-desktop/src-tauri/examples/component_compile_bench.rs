fn main() {
    let path = std::env::args().nth(1).expect("usage: component_compile_bench <wasm>");
    let mut config = wasmtime::Config::new();
    config.wasm_component_model_async(true);
    let engine = wasmtime::Engine::new(&config).expect("engine");
    let started = std::time::Instant::now();
    let component = wasmtime::component::Component::from_file(&engine, &path).expect("compile");
    println!("compiled {} in {:?}", path, started.elapsed());
    std::hint::black_box(&component);
}
