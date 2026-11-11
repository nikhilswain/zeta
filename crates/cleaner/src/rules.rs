// SPDX-License-Identifier: GPL-3.0-or-later
//! Which folders are build output: a known name, next to the project file
//! that proves its tool can make it again, and usually a marker inside.

/// The folder a candidate sits in.
pub struct Here<'a> {
    /// Names of the files and folders beside the candidate, lower case.
    pub siblings: &'a [String],
    /// Somewhere up the tree is a git repository.
    pub in_repo: bool,
}

const NODE_LOCKS: [&str; 5] = [
    "package-lock.json",
    "yarn.lock",
    "pnpm-lock.yaml",
    "bun.lockb",
    "bun.lock",
];
const PYTHON: [&str; 7] = [
    "pyproject.toml",
    "requirements.txt",
    "setup.py",
    "setup.cfg",
    "pipfile",
    "poetry.lock",
    "uv.lock",
];
const DOTNET: [&str; 3] = [".csproj", ".fsproj", ".vbproj"];

/// What the folder `name` is when it is build output its project can make
/// again; `inside(n)` says whether the folder holds a file or folder `n`.
pub fn project_junk(
    name: &str,
    here: &Here,
    inside: &dyn Fn(&str) -> bool,
) -> Option<&'static str> {
    let has = |n: &str| here.siblings.iter().any(|s| s == n);
    let any = |list: &[&str]| list.iter().any(|n| has(n));
    let ext = |list: &[&str]| {
        here.siblings
            .iter()
            .any(|s| list.iter().any(|e| s.ends_with(e)))
    };
    let gradle = any(&[
        "build.gradle",
        "build.gradle.kts",
        "settings.gradle",
        "settings.gradle.kts",
    ]);
    let name = name.to_lowercase();
    let label = match name.as_str() {
        "node_modules" if has("package.json") && (any(&NODE_LOCKS) || here.in_repo) => {
            "node_modules"
        }
        "target" if has("cargo.toml") => {
            let built = ["CACHEDIR.TAG", ".rustc_info.json", "debug", "release"];
            if !built.iter().any(|n| inside(n)) {
                return None;
            }
            "Rust build (target)"
        }
        "target" if has("pom.xml") && (inside("classes") || inside("maven-status")) => {
            "Maven build (target)"
        }
        ".venv" | "venv" if inside("pyvenv.cfg") && any(&PYTHON) => "Python environment",
        ".tox" if has("tox.ini") || has("pyproject.toml") => "tox environments",
        "obj"
            if ext(&DOTNET)
                && (inside("project.assets.json") || inside("Debug") || inside("Release")) =>
        {
            ".NET build (obj)"
        }
        "bin" if ext(&DOTNET) && (inside("Debug") || inside("Release")) => ".NET build (bin)",
        "build" if gradle => "Gradle build",
        ".gradle" if gradle => "Gradle project cache",
        "build" if has("cmakelists.txt") && inside("CMakeCache.txt") => "CMake build",
        n if n.starts_with("cmake-build-") && has("cmakelists.txt") => "CMake build",
        ".next" if has("package.json") => "Next.js build",
        ".nuxt" | ".output"
            if has("package.json") && any(&["nuxt.config.ts", "nuxt.config.js"]) =>
        {
            "Nuxt build"
        }
        ".svelte-kit" if has("package.json") => "SvelteKit build",
        ".turbo" if has("package.json") => "Turborepo cache",
        ".parcel-cache" if has("package.json") => "Parcel cache",
        ".angular" if has("angular.json") => "Angular cache",
        ".docusaurus" if has("package.json") => "Docusaurus build",
        ".expo" if has("package.json") => "Expo cache",
        ".dart_tool" if has("pubspec.yaml") => "Dart tool cache",
        ".zig-cache" | "zig-cache" if has("build.zig") => "Zig cache",
        // The standard marker a tool leaves in a folder it can rebuild.
        _ if inside("CACHEDIR.TAG") => match name.as_str() {
            ".pytest_cache" => "pytest cache",
            ".mypy_cache" => "mypy cache",
            ".ruff_cache" => "Ruff cache",
            _ if inside(".rustc_info.json") => "Rust build",
            _ => "Cache folder",
        },
        _ => return None,
    };
    Some(label)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn check(name: &str, siblings: &[&str], in_repo: bool, inner: &[&str]) -> Option<&'static str> {
        let siblings: Vec<String> = siblings.iter().map(|s| s.to_string()).collect();
        let here = Here {
            siblings: &siblings,
            in_repo,
        };
        project_junk(name, &here, &|n| inner.contains(&n))
    }

    #[test]
    fn node_modules_needs_a_project_that_can_reinstall_it() {
        let lock = ["package.json", "package-lock.json"];
        assert_eq!(
            check("node_modules", &lock, false, &[]),
            Some("node_modules")
        );
        assert_eq!(
            check("node_modules", &["package.json"], true, &[]),
            Some("node_modules")
        );
        // An installed Electron app: package.json, no lock file, no repository.
        assert_eq!(check("node_modules", &["package.json"], false, &[]), None);
        assert_eq!(check("node_modules", &["readme.md"], true, &[]), None);
    }

    #[test]
    fn build_folders_need_their_project_file_and_a_sign_of_a_build() {
        assert_eq!(
            check("target", &["cargo.toml"], false, &["CACHEDIR.TAG"]),
            Some("Rust build (target)")
        );
        assert_eq!(check("target", &["cargo.toml"], false, &["notes"]), None);
        assert_eq!(check("target", &["readme.md"], false, &["debug"]), None);
        assert_eq!(
            check(".venv", &["requirements.txt"], false, &["pyvenv.cfg"]),
            Some("Python environment")
        );
        assert_eq!(check(".venv", &[], false, &["pyvenv.cfg"]), None);
        assert_eq!(
            check("obj", &["app.csproj"], false, &["project.assets.json"]),
            Some(".NET build (obj)")
        );
        assert_eq!(check("bin", &["app.csproj"], false, &[]), None);
        assert_eq!(check("build", &["readme.md"], false, &[]), None);
        assert_eq!(
            check("build", &["build.gradle.kts"], false, &[]),
            Some("Gradle build")
        );
        assert_eq!(
            check(".next", &["package.json"], false, &[]),
            Some("Next.js build")
        );
        assert_eq!(
            check(".pytest_cache", &[], false, &["CACHEDIR.TAG"]),
            Some("pytest cache")
        );
        assert_eq!(check("src", &["cargo.toml"], true, &[]), None);
    }
}
