//! Runs the asset pipeline: exports changed `.blend` files to `assets/models/`.
//! It never fails the build when Blender is missing.

fn main() {
    assetpipe::build_script_main();
}
