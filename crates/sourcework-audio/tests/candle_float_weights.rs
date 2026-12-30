//! Integration test binary with `harness = false` so `fn main()` executes on
//! the process's single OS thread (no libtest worker threads) before calling
//! `prefer_float_weights()`.

#[cfg(all(target_arch = "x86_64", not(target_feature = "avx2")))]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod x86_scalar {
    use std::process::Command;
    use std::sync::Arc;

    use candle_core::quantized::{GgmlDType, QMatMul, QTensor};
    use candle_core::{DType, Device, Tensor};

    const CHILD_MODE_ENV: &str = "SOURCEWORK_CANDLE_FLOAT_WEIGHTS_CHILD";

    /// A candle upgrade could rename the switch and quietly bring back the
    /// scalar q8 kernels, which take a minute over a short sentence.
    fn loads_as_floats() -> bool {
        let weights = Tensor::zeros((2, 32), DType::F32, &Device::Cpu).unwrap();
        let weights = QTensor::quantize(&weights, GgmlDType::Q8_0).unwrap();
        matches!(
            QMatMul::from_arc(Arc::new(weights)).unwrap(),
            QMatMul::Tensor(_)
        )
    }

    pub fn run() {
        let mode = std::env::var(CHILD_MODE_ENV).ok();
        match mode.as_deref() {
            Some("default") => {
                // Parent removed `CANDLE_DEQUANTIZE_ALL` before exec.
                assert!(
                    !loads_as_floats(),
                    "expected Q8_0 weights to remain quantized when CANDLE_DEQUANTIZE_ALL is unset"
                );
            }
            Some("float") => {
                // Parent removed `CANDLE_DEQUANTIZE_ALL` before exec;
                // `harness = false` guarantees `main` is still single-threaded
                // with no libtest workers.
                // SAFETY: no other thread exists in this process yet.
                #[allow(unsafe_code)]
                unsafe {
                    sourcework_audio::transcription::engine::prefer_float_weights();
                }
                assert!(
                    loads_as_floats(),
                    "expected prefer_float_weights() to make Candle load Q8_0 weights as floats"
                );
            }
            Some(other) => {
                assert_eq!(other, "", "unexpected {CHILD_MODE_ENV} value: {other}");
            }
            None => {
                // Run each phase in its own fresh child process so `set_var`
                // never runs after another thread exists and each phase sees an
                // uninitialized `DEQUANTIZE_ALL` thread-local.
                let exe = std::env::current_exe().expect("locate current test executable");
                for child_mode in ["default", "float"] {
                    let status = Command::new(&exe)
                        .env_remove("CANDLE_DEQUANTIZE_ALL")
                        .env(CHILD_MODE_ENV, child_mode)
                        .status()
                        .expect("spawn candle_float_weights child process");
                    assert!(
                        status.success(),
                        "candle_float_weights child mode '{child_mode}' failed with {status}"
                    );
                }
            }
        }
    }
}

fn main() {
    #[cfg(all(target_arch = "x86_64", not(target_feature = "avx2")))]
    x86_scalar::run();
}
