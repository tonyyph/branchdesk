// The app uses the demo's shared code (../src) and the helper
// (../../../packages/rn-trace) straight from the repository.
const path = require("path");
const { getDefaultConfig } = require("expo/metro-config");

const config = getDefaultConfig(__dirname);
const repo = path.resolve(__dirname, "../../..");
config.watchFolders = [path.resolve(__dirname, ".."), path.join(repo, "packages/rn-trace")];
config.resolver.nodeModulesPaths = [path.join(__dirname, "node_modules")];
module.exports = config;
