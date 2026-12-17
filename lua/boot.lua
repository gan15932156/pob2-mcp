-- Stands in for SimpleGraphic, the native window/renderer that normally hosts Path of Building,
-- then starts PoB exactly as its own launcher would. Runs with the working directory set to PoB's
-- script folder. Inflate, Deflate and __log are registered by the Rust host before this runs.

package.path = "./?.lua;./lua/?.lua;./lua/?/init.lua;../runtime/lua/?.lua;../runtime/lua/?/init.lua"
package.cpath = "./?.dll;../runtime/?.dll"
arg = {}

-- stdout carries the MCP protocol, so everything PoB prints goes to stderr instead.
function print(...)
	local parts = {}
	for i = 1, select("#", ...) do parts[i] = tostring((select(i, ...))) end
	__log(table.concat(parts, "\t"))
end
function ConPrintf(fmt, ...)
	local ok, text = pcall(string.format, fmt, ...)
	__log(ok and text or tostring(fmt))
end

local function noop() end
for _, name in ipairs({
	"SetMainObject", "SetClearColor", "SetDrawLayer", "SetViewport", "SetBlendMode", "SetDrawColor",
	"SetDPIScaleOverridePercent", "DrawImage", "DrawImageQuad", "DrawString", "RenderInit", "NewArtHandle",
	"NewFileSearch", "SetWindowTitle", "SetCursorPos", "ShowCursor", "IsKeyDown", "Copy", "Paste", "MakeDir",
	"RemoveDir", "SetWorkDir", "LaunchSubScript", "AbortSubScript", "IsSubScriptRunning", "ConPrintTable",
	"ConExecute", "ConClear", "SpawnProcess", "OpenURL", "SetProfiling", "TakeScreenshot", "Restart", "Exit",
	"SetForeground", "GetCloudProvider",
}) do
	_G[name] = noop
end

local callbacks, mainObject = {}, nil
function SetCallback(name, func) callbacks[name] = func end
function GetCallback(name) return callbacks[name] end
function SetMainObject(object) mainObject = object end

local function runCallback(name, ...)
	if callbacks[name] then return callbacks[name](...) end
	if mainObject and mainObject[name] then return mainObject[name](mainObject, ...) end
end

local image = {}
image.__index = image
function image:Load() self.valid = true end
function image:Unload() self.valid = false end
function image:IsValid() return self.valid end
function image:IsLoading() return false end
function image:ImageSize() return 1, 1 end
image.SetLoadingPriority, image.LoadArtRectangle, image.LoadArtArcBand = noop, noop, noop
function NewImageHandle() return setmetatable({}, image) end

function GetScreenSize() return 1920, 1080 end
function GetScreenScale() return 1 end
function GetDPIScaleOverridePercent() return 1 end
function GetDrawLayer() return 0, 0 end
function GetDrawColor() return 1, 1, 1, 1 end
function DrawStringWidth() return 1 end
function DrawStringCursorIndex() return 0 end
function GetAsyncCount() return 0 end
function GetCursorPos() return 0, 0 end
function GetTime() return math.floor(os.clock() * 1000) end
function GetScriptPath() return "." end
function GetRuntimePath() return "." end
function GetWorkDir() return "." end
-- Deliberately not the user's real folder: PoB must never read or rewrite their Settings.xml, which
-- can hold account tokens. Build files are read and written by the Rust host.
function GetUserPath() return "./__pob2_mcp_no_user_path__" end
function StripEscapes(text)
	return (text:gsub("%^%d", ""):gsub("%^x%x%x%x%x%x%x", ""))
end

function PCall(func, ...)
	local ret = { pcall(func, ...) }
	if not ret[1] then return ret[2] end
	return nil, unpack(ret, 2, table.maxn(ret))
end
local function load(name)
	if not name:match("%.lua") then name = name .. ".lua" end
	return assert(loadfile(name))
end
function LoadModule(name, ...) return load(name)(...) end
function PLoadModule(name, ...) return PCall(load(name), ...) end

local l_require = require
function require(name)
	if name == "lcurl.safe" then return end
	return l_require(name)
end

LoadModule("Launch")
launch.CheckForUpdate = noop

runCallback("OnInit")
if launch.promptMsg then error("Path of Building failed to start: " .. StripEscapes(launch.promptMsg)) end

function __frame()
	runCallback("OnFrame")
	if launch.promptMsg then
		local msg = StripEscapes(launch.promptMsg)
		launch.promptMsg = nil
		error(msg, 0)
	end
end

-- The first frame creates the empty build; the unique and rare item databases load across later frames.
repeat __frame() until not main.onFrameFuncs["LoadItems"]
