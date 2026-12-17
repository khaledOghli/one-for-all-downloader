"""Writes OneForAll.xcodeproj. Folders are synchronised, so new files need no edits."""
import hashlib, os
os.chdir(os.path.dirname(os.path.abspath(__file__)))
# One version for every system, in VERSION at the top of the repository.
version = open('../../VERSION').read().strip()
def i(n): return hashlib.sha256(n.encode()).hexdigest()[:24].upper()
common = 'SWIFT_VERSION = 6.0; IPHONEOS_DEPLOYMENT_TARGET = 17.0; TARGETED_DEVICE_FAMILY = "1,2"; SWIFT_DEFAULT_ACTOR_ISOLATION = MainActor; SWIFT_APPROACHABLE_CONCURRENCY = YES; CODE_SIGN_STYLE = Automatic; DEVELOPMENT_TEAM = ""; MARKETING_VERSION = ' + version + '; CURRENT_PROJECT_VERSION = 1; GENERATE_INFOPLIST_FILE = YES; SDKROOT = iphoneos; '
T = {
 "OneForAll": ("com.apple.product-type.application", "OneForAll.app", "wrapper.application", ["App", "Shared"], 'SWIFT_OBJC_BRIDGING_HEADER = App/Engine/Bridge.h; ENABLE_USER_SCRIPT_SANDBOXING = NO; FRAMEWORK_SEARCH_PATHS = "$(inherited) $(PROJECT_DIR)/Engine"; OTHER_LDFLAGS = "$(inherited) -framework JavaScriptCore"; PRODUCT_BUNDLE_IDENTIFIER = dev.oneforall.app; INFOPLIST_FILE = App/Info.plist; INFOPLIST_KEY_CFBundleDisplayName = "One for All"; CODE_SIGN_ENTITLEMENTS = App/App.entitlements; ASSETCATALOG_COMPILER_APPICON_NAME = AppIcon; INFOPLIST_KEY_UISupportedInterfaceOrientations_iPhone = "UIInterfaceOrientationPortrait UIInterfaceOrientationLandscapeLeft UIInterfaceOrientationLandscapeRight"; INFOPLIST_KEY_UISupportedInterfaceOrientations_iPad = "UIInterfaceOrientationPortrait UIInterfaceOrientationPortraitUpsideDown UIInterfaceOrientationLandscapeLeft UIInterfaceOrientationLandscapeRight"; LD_RUNPATH_SEARCH_PATHS = "$(inherited) @executable_path/Frameworks";'),
 "Share": ("com.apple.product-type.app-extension", "Share.appex", "wrapper.app-extension", ["Share", "Shared"], 'PRODUCT_BUNDLE_IDENTIFIER = dev.oneforall.app.share; INFOPLIST_FILE = Share/Info.plist; INFOPLIST_KEY_CFBundleDisplayName = "One for All"; CODE_SIGN_ENTITLEMENTS = Share/Share.entitlements; SKIP_INSTALL = YES; APPLICATION_EXTENSION_API_ONLY = YES; LD_RUNPATH_SEARCH_PATHS = "$(inherited) @executable_path/Frameworks @executable_path/../../Frameworks";'),
 # The same sheet in the list of actions, as "Download with One for All": it starts at once. It needs
 # no App Group (one more thing to set up for every Apple Account): the link rides in the one that opens the app.
 # Its icon is only a shape: iOS draws it from the transparency of Action/Assets.xcassets (made by icons.py).
 "Action": ("com.apple.product-type.app-extension", "Action.appex", "wrapper.app-extension", ["Action", "Share", "Shared"], 'PRODUCT_BUNDLE_IDENTIFIER = dev.oneforall.app.action; INFOPLIST_FILE = Action/Info.plist; INFOPLIST_KEY_CFBundleDisplayName = "Download with One for All"; ASSETCATALOG_COMPILER_APPICON_NAME = AppIcon; SKIP_INSTALL = YES; APPLICATION_EXTENSION_API_ONLY = YES; LD_RUNPATH_SEARCH_PATHS = "$(inherited) @executable_path/Frameworks @executable_path/../../Frameworks";'),
 # LAME (LGPL) is a framework of its own, so that anyone can put another one in its place.
 "Lame": ("com.apple.product-type.framework", "Lame.framework", "wrapper.framework", ["lame"], 'PRODUCT_BUNDLE_IDENTIFIER = dev.oneforall.app.lame; GCC_WARN_INHIBIT_ALL_WARNINGS = YES; GCC_PREPROCESSOR_DEFINITIONS = "$(inherited) HAVE_CONFIG_H=1"; HEADER_SEARCH_PATHS = "$(PROJECT_DIR)/../lame/include $(PROJECT_DIR)/../lame/src"; DYLIB_INSTALL_NAME_BASE = "@rpath"; INSTALL_PATH = "$(LOCAL_LIBRARY_DIR)/Frameworks"; SKIP_INSTALL = YES; DEFINES_MODULE = NO; APPLICATION_EXTENSION_API_ONLY = YES; MARKETING_VERSION = 3.100;'),
 "Tests": ("com.apple.product-type.bundle.unit-test", "Tests.xctest", "wrapper.cfbundle", ["Tests"], 'PRODUCT_BUNDLE_IDENTIFIER = dev.oneforall.app.tests; TEST_HOST = "$(BUILT_PRODUCTS_DIR)/OneForAll.app/OneForAll"; BUNDLE_LOADER = "$(TEST_HOST)";'),
 # App Store screenshots, driven through the real app: the Shots scheme.
 "Shots": ("com.apple.product-type.bundle.ui-testing", "Shots.xctest", "wrapper.cfbundle", ["Shots"], 'PRODUCT_BUNDLE_IDENTIFIER = dev.oneforall.app.shots; TEST_TARGET_NAME = OneForAll; SWIFT_DEFAULT_ACTOR_ISOLATION = nonisolated;'),
}
o = []
def add(id, body): o.append(f"\t\t{id} = {{{body}}};")
roots = ("App", "Share", "Action", "Shared", "Tests", "Shots", "lame")
for f in roots:
    skips = {"App": [("OneForAll", "Info.plist, python/engine.py")], "Share": [("Share", "Info.plist"), ("Action", "Info.plist")], "Action": [("Action", "Info.plist")]}.get(f, [])
    exid = lambda t, f=f: i("ex" + f) if t == f or (f, t) == ("App", "OneForAll") else i("ex" + f + t)
    ex = f'exceptions = ({"".join(exid(t) + "," for t, _ in skips)}); ' if skips else ""
    add(i("g" + f), f'isa = PBXFileSystemSynchronizedRootGroup; {ex}{'name = lame; path = ../lame/src' if f == "lame" else f"path = {f}"}; sourceTree = "<group>"; ')
    for t, files in skips: add(exid(t), f'isa = PBXFileSystemSynchronizedBuildFileExceptionSet; membershipExceptions = ({files},); target = {i("t"+t)}; ')
for n, (kind, product, ft, folders, extra) in T.items():
    add(i("p" + n), f'isa = PBXFileReference; explicitFileType = {ft}; includeInIndex = 0; path = {product}; sourceTree = BUILT_PRODUCTS_DIR; ')
    for ph, isa in (("s", "PBXSourcesBuildPhase"), ("f", "PBXFrameworksBuildPhase"), ("r", "PBXResourcesBuildPhase")):
        files = i("bfpy") + "," + i("bflame") + "," if ph == "f" and n == "OneForAll" else ""
        add(i(ph + n), f'isa = {isa}; buildActionMask = 2147483647; files = ({files}); runOnlyForDeploymentPostprocessing = 0; ')
    phases = [i("s" + n), i("f" + n), i("r" + n)] + ([i("embedpy"), i("python"), i("embed")] if n == "OneForAll" else [])
    deps = {"OneForAll": ["Share", "Action", "Lame"], "Tests": ["OneForAll"], "Shots": ["OneForAll"]}.get(n, [])
    for d in deps:
        add(i("x" + n + d), f'isa = PBXContainerItemProxy; containerPortal = {i("project")}; proxyType = 1; remoteGlobalIDString = {i("t"+d)}; remoteInfo = {d}; ')
        add(i("d" + n + d), f'isa = PBXTargetDependency; target = {i("t"+d)}; targetProxy = {i("x"+n+d)}; ')
    add(i("t" + n), f'isa = PBXNativeTarget; buildConfigurationList = {i("l"+n)}; buildPhases = ({",".join(phases)},); buildRules = (); dependencies = ({"".join(i("d"+n+d)+"," for d in deps)}); fileSystemSynchronizedGroups = ({",".join(i("g"+f) for f in folders)},); name = {n}; productName = {n}; productReference = {i("p"+n)}; productType = "{kind}"; ')
    for c in ("Debug", "Release"):
        opt = 'SWIFT_ACTIVE_COMPILATION_CONDITIONS = DEBUG; SWIFT_OPTIMIZATION_LEVEL = "-Onone"; ENABLE_TESTABILITY = YES; ONLY_ACTIVE_ARCH = YES; ' if c == "Debug" else 'SWIFT_COMPILATION_MODE = wholemodule; '
        add(i("c" + n + c), f'isa = XCBuildConfiguration; buildSettings = {{PRODUCT_NAME = "$(TARGET_NAME)"; {common}{opt}{extra} }}; name = {c}; ')
    add(i("l" + n), f'isa = XCConfigurationList; buildConfigurations = ({i("c"+n+"Debug")},{i("c"+n+"Release")},); defaultConfigurationName = Release; ')
add(i("bf"), f'isa = PBXBuildFile; fileRef = {i("pShare")}; settings = {{ATTRIBUTES = (RemoveHeadersOnCopy, ); }}; ')
add(i("bfAction"), f'isa = PBXBuildFile; fileRef = {i("pAction")}; settings = {{ATTRIBUTES = (RemoveHeadersOnCopy, ); }}; ')
add(i("embed"), f'isa = PBXCopyFilesBuildPhase; buildActionMask = 2147483647; dstPath = ""; dstSubfolderSpec = 13; files = ({i("bf")},{i("bfAction")},); name = "Embed Extensions"; runOnlyForDeploymentPostprocessing = 0; ')
add(i("pyfw"), 'isa = PBXFileReference; lastKnownFileType = wrapper.xcframework; name = Python.xcframework; path = Engine/Python.xcframework; sourceTree = "<group>"; ')
add(i("bfpy"), f'isa = PBXBuildFile; fileRef = {i("pyfw")}; ')
add(i("bfpye"), f'isa = PBXBuildFile; fileRef = {i("pyfw")}; settings = {{ATTRIBUTES = (CodeSignOnCopy, RemoveHeadersOnCopy, ); }}; ')
add(i("bflame"), f'isa = PBXBuildFile; fileRef = {i("pLame")}; ')
add(i("bflamee"), f'isa = PBXBuildFile; fileRef = {i("pLame")}; settings = {{ATTRIBUTES = (CodeSignOnCopy, RemoveHeadersOnCopy, ); }}; ')
add(i("embedpy"), f'isa = PBXCopyFilesBuildPhase; buildActionMask = 2147483647; dstPath = ""; dstSubfolderSpec = 10; files = ({i("bfpye")},{i("bflamee")},); name = "Embed Python and LAME"; runOnlyForDeploymentPostprocessing = 0; ')
script = """set -e
cd "$PROJECT_DIR"
[ -d Engine/Python.xcframework ] || { echo "error: run ./fetch-engine.sh first"; exit 1; }
mkdir -p "$CODESIGNING_FOLDER_PATH/python-app"
cp App/python/engine.py "$CODESIGNING_FOLDER_PATH/python-app/"
cp -R Engine/app_packages "$CODESIGNING_FOLDER_PATH/"
# OpenSSL inside _ssl and _hashlib needs a privacy manifest (App Store rule ITMS-91061);
# install_python moves <module>.xcprivacy into the module's framework.
for d in Engine/Python.xcframework/*/lib-*/python3.*/lib-dynload; do
  for m in _ssl _hashlib; do cp OpenSSL.xcprivacy "$d/$m.xcprivacy"; done
done
. Engine/Python.xcframework/build/utils.sh
export EXPANDED_CODE_SIGN_IDENTITY="${EXPANDED_CODE_SIGN_IDENTITY:--}"
install_python Engine/Python.xcframework
"""
quoted = script.replace("\\", "\\\\").replace('"', '\\"').replace("\n", "\\n")
add(i("python"), f'isa = PBXShellScriptBuildPhase; alwaysOutOfDate = 1; buildActionMask = 2147483647; files = (); inputPaths = (); outputPaths = (); name = "Install Python"; runOnlyForDeploymentPostprocessing = 0; shellPath = /bin/bash; shellScript = "{quoted}"; ')
add(i("products"), f'isa = PBXGroup; children = ({",".join(i("p"+n) for n in T)},); name = Products; sourceTree = "<group>"; ')
add(i("root"), f'isa = PBXGroup; children = ({",".join(i("g"+f) for f in roots)},{i("pyfw")},{i("products")},); sourceTree = "<group>"; ')
for c in ("Debug", "Release"): add(i("cp" + c), f'isa = XCBuildConfiguration; buildSettings = {{ALWAYS_SEARCH_USER_PATHS = NO; CLANG_ENABLE_MODULES = YES; }}; name = {c}; ')
add(i("lp"), f'isa = XCConfigurationList; buildConfigurations = ({i("cpDebug")},{i("cpRelease")},); defaultConfigurationName = Release; ')
groups = " ".join(f'{i("t"+n)} = {{SystemCapabilities = {{com.apple.ApplicationGroups.iOS = {{enabled = 1; }}; }}; }};' for n in ("OneForAll", "Share"))
add(i("project"), f'isa = PBXProject; attributes = {{BuildIndependentTargetsInParallel = 1; LastUpgradeCheck = 2600; TargetAttributes = {{{groups}}}; }}; buildConfigurationList = {i("lp")}; compatibilityVersion = "Xcode 16.0"; developmentRegion = en; hasScannedForEncodings = 0; knownRegions = (en, Base,); mainGroup = {i("root")}; productRefGroup = {i("products")}; projectDirPath = ""; projectRoot = ""; targets = ({",".join(i("t"+n) for n in T)},); ')
os.makedirs("OneForAll.xcodeproj/xcshareddata/xcschemes", exist_ok=True)
open("OneForAll.xcodeproj/project.pbxproj", "w").write("// !$*UTF8*$!\n{\n\tarchiveVersion = 1;\n\tclasses = {};\n\tobjectVersion = 77;\n\tobjects = {\n" + "\n".join(o) + f"\n\t}};\n\trootObject = {i('project')};\n}}\n")
ref = lambda n: f'<BuildableReference BuildableIdentifier="primary" BlueprintIdentifier="{i("t"+n)}" BuildableName="{T[n][1]}" BlueprintName="{n}" ReferencedContainer="container:OneForAll.xcodeproj"></BuildableReference>'
open("OneForAll.xcodeproj/xcshareddata/xcschemes/OneForAll.xcscheme", "w").write(f'''<?xml version="1.0" encoding="UTF-8"?>
<Scheme LastUpgradeVersion="2600" version="1.7"><BuildAction parallelizeBuildables="YES" buildImplicitDependencies="YES"><BuildActionEntries><BuildActionEntry buildForTesting="YES" buildForRunning="YES" buildForProfiling="YES" buildForArchiving="YES" buildForAnalyzing="YES">{ref("OneForAll")}</BuildActionEntry></BuildActionEntries></BuildAction>
<TestAction buildConfiguration="Debug"><Testables><TestableReference skipped="NO">{ref("Tests")}</TestableReference></Testables></TestAction><LaunchAction buildConfiguration="Debug"><BuildableProductRunnable>{ref("OneForAll")}</BuildableProductRunnable></LaunchAction><ArchiveAction buildConfiguration="Release"></ArchiveAction></Scheme>''')
# Release, like the App Store build, so the screenshots show what people get.
open("OneForAll.xcodeproj/xcshareddata/xcschemes/Shots.xcscheme", "w").write(f'''<?xml version="1.0" encoding="UTF-8"?>
<Scheme LastUpgradeVersion="2600" version="1.7"><BuildAction parallelizeBuildables="YES" buildImplicitDependencies="YES"><BuildActionEntries><BuildActionEntry buildForTesting="YES" buildForRunning="YES" buildForProfiling="NO" buildForArchiving="NO" buildForAnalyzing="NO">{ref("OneForAll")}</BuildActionEntry></BuildActionEntries></BuildAction>
<TestAction buildConfiguration="Release"><Testables><TestableReference skipped="NO">{ref("Shots")}</TestableReference></Testables></TestAction><LaunchAction buildConfiguration="Release"><BuildableProductRunnable>{ref("OneForAll")}</BuildableProductRunnable></LaunchAction></Scheme>''')
