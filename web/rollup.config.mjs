import rust from "@wasm-tool/rollup-plugin-rust";
import serve from "rollup-plugin-serve";
import livereload from "rollup-plugin-livereload";
import terser from "@rollup/plugin-terser";

const is_watch = !!process.env.ROLLUP_WATCH;

export default {
    input: {
        index: "./Cargo.toml",
    },
    output: {
        dir: "dist/js",
        // Плагин 3.x инициализирует wasm через top-level await и `import.meta.url`: нужен ES-модуль.
        format: "es",
        sourcemap: true,
    },
    plugins: [
        rust({
            // Rust emits saturating float-to-int conversions; allow the corresponding
            // WebAssembly nontrapping-fptoint feature during Binaryen validation.
            extraArgs: {
                wasmOpt: [
                    "-O",
                    "--enable-threads",
                    "--enable-bulk-memory",
                    "--enable-bulk-memory-opt",
                    "--enable-nontrapping-float-to-int",
                ],
            },
        }),

        is_watch && serve({
            contentBase: "dist",
            open: true,
        }),

        is_watch && livereload("dist"),

        !is_watch && terser(),
    ],
};
