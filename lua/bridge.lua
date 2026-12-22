-- Exposes the running Path of Building instance as a set of JSON commands.
-- Every command goes through PoB's own tabs and calculators; nothing here computes a game stat itself.

local json = require("dkjson")
local commands = {}

local function fail(fmt, ...) error(string.format(fmt, ...), 0) end
local function bld() return main.modes.BUILD end
local function array(t) return setmetatable(t or {}, { __jsontype = "array" }) end
local function object(t) return setmetatable(t or {}, { __jsontype = "object" }) end
local function clean(text) return text and StripEscapes(tostring(text)) or nil end
local function round(n)
	if n ~= n or n == math.huge or n == -math.huge then return tostring(n) end
	return math.floor(n * 1000 + 0.5) / 1000
end

-- True when every word of the query appears in the text.
local function matches(text, query)
	if not query or query == "" then return true end
	text = text:lower()
	for word in query:lower():gmatch("%S+") do
		if not text:find(word, 1, true) then return false end
	end
	return true
end

-- Sorts search results so that those whose name matches the query come before those whose text does.
local function sortFound(found, query, before)
	local named = {}
	for _, entry in ipairs(found) do named[entry] = matches(entry.name, query) end
	table.sort(found, function(a, b)
		if named[a] ~= named[b] then return named[a] end
		return before(a, b)
	end)
end

local function limited(list, limit)
	local total = #list
	for i = total, (limit or 25) + 1, -1 do list[i] = nil end
	return array(list), total
end

local function cleanLines(lines)
	local out = array()
	for _, line in ipairs(lines or {}) do out[#out + 1] = clean(line) end
	return out
end

-- Stats ---------------------------------------------------------------------------------------

-- The stats PoB would show in its sidebar for the current main skill, keyed by output name.
local function displayedStats()
	local b, out = bld(), {}
	local function collect(list, actor, prefix)
		if not actor or not actor.mainSkill then return end
		local flags = actor.mainSkill.activeEffect.statSet.skillFlags
		for _, entry in ipairs(list) do
			if entry.stat and (not entry.flag or flags[entry.flag]) and not (entry.notFlag and flags[entry.notFlag]) then
				local value = actor.output[entry.stat]
				if entry.childStat and type(value) == "table" then value = value[entry.childStat] end
				if type(value) == "number" and value ~= 0 and (not entry.condFunc or entry.condFunc(value, actor.output)) then
					out[prefix .. entry.stat .. (entry.childStat or "")] = round(value)
				end
			end
		end
	end
	local env = b.calcsTab.mainEnv
	collect(b.displayStats, env.player, "")
	collect(b.minionDisplayStats, env.minion, "Minion")
	-- The sidebar hides this for skills rated per use, but it is the only figure there that includes speed.
	if (env.player.output.TotalDPS or 0) ~= 0 then out.TotalDPS = round(env.player.output.TotalDPS) end
	return out
end

-- PoB rates some skills, such as slow or cooldown attacks, by damage per use instead of per second.
local function isRatedPerUse()
	local skill = bld().calcsTab.mainEnv.player.mainSkill
	return skill and skill.activeEffect.statSet.skillFlags.showAverage or false
end

local function ratingNote(stat)
	if isRatedPerUse() and (not stat or stat == "CombinedDPS") then
		return "Path of Building rates this skill per use, so CombinedDPS is damage per use and ignores speed. TotalDPS includes speed but not damage over time."
	end
end

local function statDelta(before, after)
	local delta = object()
	for key, value in pairs(after) do
		if before[key] ~= value then delta[key] = array({ before[key] or 0, value }) end
	end
	for key, value in pairs(before) do
		if after[key] == nil then delta[key] = array({ value, 0 }) end
	end
	return delta
end


local function points()
	local b = bld()
	local used, ascendancy, _, sockets, set1, set2, set3 = b.spec:CountAllocNodes()
	local output = b.calcsTab.mainOutput
	return {
		-- Each weapon set spends the same points, so only the set using the most counts.
		used = used - (set1 + set2 + set3 - math.max(set1, set2, set3)),
		max_at_level_with_all_quests = b.characterLevel - 1 + b.maxWeaponSets + (output.ExtraPoints or 0),
		ascendancy_used = ascendancy,
		ascendancy_max = 8,
		weapon_set_1 = set1,
		weapon_set_2 = set2,
		weapon_set_3 = b.itemsTab:GetWeaponSetCount() == 3 and set3 or nil,
		weapon_set_max = b.maxWeaponSets + (output.PassivePointsToWeaponSetPoints or 0),
		jewel_sockets = sockets,
	}
end

local function warnings()
	local lines, spent = cleanLines(bld().controls.warnings.lines), points()
	if spent.used > spent.max_at_level_with_all_quests then
		lines[#lines + 1] = string.format("%d passive points are allocated, but level %d has at most %d",
			spent.used, bld().characterLevel, spent.max_at_level_with_all_quests)
	end
	return lines
end

local function findStat(name)
	for _, entry in ipairs(data.powerStatList) do
		if entry.stat and (entry.stat == name or entry.label == name) then return entry end
	end
	local names = {}
	for _, entry in ipairs(data.powerStatList) do
		if entry.stat and not entry.stat:match("^Minion") then names[#names + 1] = entry.stat end
	end
	fail("Unknown ranking stat '%s'. Use one of: %s", tostring(name), table.concat(names, ", "))
end

-- Build state and transactions ------------------------------------------------------------------

local undoStack = {}

-- Path of Building sets an Auto level from the passive points only after it calculates, so a frame
-- that changes the level needs a second calculation.
local function settle()
	__frame()
	local b = bld()
	if b.calcsTab.mainEnv.player.level ~= b.characterLevel then
		b.buildFlag = true
		__frame()
	end
end

local function recalculate()
	bld().buildFlag = true
	settle()
end

local function snapshot()
	return { xml = bld():SaveDB("snapshot"), name = bld().buildName }
end

local function restore(state)
	main:SetMode("BUILD", false, state.name, state.xml)
	settle()
end

-- Runs a change as a unit: undone if it fails or is only a preview, and reported as a stat delta.
local function change(args, apply)
	local state, before = snapshot(), displayedStats()
	local ok, result = pcall(function()
		local r = apply() or {}
		recalculate()
		return r
	end)
	if not ok then
		restore(state)
		error(result, 0)
	end
	result.stat_changes = statDelta(before, displayedStats())
	result.warnings = warnings()
	if args.preview then
		restore(state)
		result.preview = true
	else
		undoStack[#undoStack + 1] = state
		if #undoStack > 50 then table.remove(undoStack, 1) end
	end
	return result
end

function commands.undo(args)
	local steps = math.min(args.steps or 1, #undoStack)
	if steps < 1 then fail("Nothing to undo") end
	local before, state = displayedStats(), nil
	for _ = 1, steps do state = table.remove(undoStack) end
	restore(state)
	return { undone = steps, remaining = #undoStack, stat_changes = statDelta(before, displayedStats()) }
end

local function findClass(tree, name)
	local names = {}
	for classId, class in pairs(tree.classes) do
		if class.name:lower() == name:lower() then return classId, class end
		names[#names + 1] = class.name
	end
	table.sort(names)
	fail("Unknown class '%s'. Classes: %s", name, table.concat(names, ", "))
end

local function findAscendancy(class, name)
	local names = {}
	for id, ascendancy in pairs(class.classes) do
		if ascendancy.name:lower() == name:lower() then return id end
		names[#names + 1] = ascendancy.name
	end
	table.sort(names)
	fail("%s has no ascendancy '%s'. Options: %s", class.name, name, table.concat(names, ", "))
end

local function applyCharacter(args)
	local b = bld()
	local spec = b.spec
	if args.class then
		local classId = findClass(spec.tree, args.class)
		if classId ~= spec.curClassId then spec:SelectClass(classId) end
	end
	if args.ascendancy then
		spec:SelectAscendClass(findAscendancy(spec.curClass, args.ascendancy))
	end
	if args.level then
		b.characterLevelAutoMode = false
		b.characterLevel = math.max(1, math.min(100, args.level))
		b.controls.characterLevel:SetText(tostring(b.characterLevel))
		b.configTab:BuildModList()
	end
end

local function describeGem(gem)
	return {
		name = clean(gem.nameSpec),
		level = gem.level,
		quality = (gem.quality or 0) > 0 and gem.quality or nil,
		corrupted_level = gem.corrupted and gem.corruptLevel or nil,
		support = gem.gemData and gem.gemData.grantedEffect.support or nil,
		disabled = gem.enabled == false or nil,
		error = clean(gem.errMsg),
	}
end

-- The weapon sets a group is used in, or nil when it is used in all of them.
local function weaponSets(group)
	local count, sets = bld().itemsTab:GetWeaponSetCount(), array()
	for set = 1, count do
		if group["set" .. set] ~= false then sets[#sets + 1] = set end
	end
	return #sets < count and sets or nil
end

local function describeGroups()
	local b, groups = bld(), array()
	for index, group in ipairs(b.skillsTab.socketGroupList) do
		local gems, active = array(), array()
		for _, gem in ipairs(group.gemList) do gems[#gems + 1] = describeGem(gem) end
		for _, skill in ipairs(group.displaySkillList or {}) do
			active[#active + 1] = skill.activeEffect.grantedEffect.name
		end
		groups[index] = {
			group = index,
			label = group.label ~= "" and clean(group.label) or nil,
			main = index == b.mainSocketGroup or nil,
			active_skills = active,
			main_active_skill = #active > 1 and group.mainActiveSkill or nil,
			gems = gems,
			enabled = group.enabled and true or false,
			include_in_full_dps = group.includeInFullDPS or nil,
			weapon_sets = weaponSets(group),
			granted_by = clean(group.source),
		}
	end
	return groups
end

local function describeItems()
	local b, items = bld(), array()
	for _, slot in ipairs(b.itemsTab.orderedSlots) do
		local item = b.itemsTab.items[slot.selItemId]
		if item and not slot.inactive then
			items[#items + 1] = {
				slot = slot.slotName,
				name = clean(item.name),
				rarity = item.rarity,
				active = slot.controls.activate and (slot.active and true or false) or nil,
			}
		end
	end
	return items
end

local function describeTree()
	local tree = { keystones = array(), notables = array(), ascendancy = array(), jewel_sockets = array(), quest_rewards = array(), attributes = object(), small_passives = 0 }
	local spec = bld().spec
	for id, node in pairs(spec.allocNodes) do
		if node.type == "ClassStart" or node.type == "AscendClassStart" then
			-- Free starting points, not a choice.
		elseif node.isQuestReward then
			-- A reward with a choice takes the chosen option's name, so report both.
			local name = spec.tree.nodes[id].dn
			tree.quest_rewards[#tree.quest_rewards + 1] = node.isMultipleChoiceVariant and name .. ": " .. node.dn or name
		elseif node.ascendancyName then
			if node.type == "Notable" then tree.ascendancy[#tree.ascendancy + 1] = node.dn end
		elseif node.type == "Keystone" then tree.keystones[#tree.keystones + 1] = node.dn
		elseif node.type == "Notable" then tree.notables[#tree.notables + 1] = node.dn
		elseif node.type == "Socket" then tree.jewel_sockets[#tree.jewel_sockets + 1] = id
		elseif node.isAttribute then tree.attributes[node.dn] = (tree.attributes[node.dn] or 0) + 1
		else tree.small_passives = tree.small_passives + 1 end
	end
	for _, key in ipairs({ "keystones", "notables", "ascendancy", "jewel_sockets", "quest_rewards" }) do table.sort(tree[key]) end
	return tree
end

function commands.get_build()
	local b = bld()
	local skill = b.calcsTab.mainEnv.player.mainSkill
	local flags = skill and skill.activeEffect.statSet.skillFlags
	return {
		name = b.buildName,
		class = b.spec.curClassName,
		ascendancy = b.spec.curAscendClassName,
		level = b.characterLevel,
		tree_version = b.spec.treeVersion,
		points = points(),
		main_skill = skill and skill.activeEffect.grantedEffect.name,
		main_skill_note = ratingNote(),
		main_skill_disabled = flags and flags.disable and clean(skill.disableReason) or nil,
		skills = describeGroups(),
		items = describeItems(),
		tree = describeTree(),
		stats = object(displayedStats()),
		warnings = warnings(),
	}
end

function commands.new_build(args)
	local state = snapshot()
	local ok, err = pcall(function()
		main:SetMode("BUILD", false, args.name or "New build")
		__frame()
		applyCharacter(args)
		recalculate()
	end)
	if not ok then
		restore(state)
		error(err, 0)
	end
	undoStack = {}
	return commands.get_build()
end

function commands.load_xml(args)
	local state = snapshot()
	local ok, err = pcall(restore, args)
	if not ok then
		restore(state)
		error(err, 0)
	end
	undoStack = {}
	return commands.get_build()
end

function commands.save_xml()
	return { xml = bld():SaveDB("export"), name = bld().buildName }
end

function commands.set_character(args)
	return change(args, function()
		local before = points().used
		applyCharacter(args)
		local b = bld()
		return {
			class = b.spec.curClassName,
			ascendancy = b.spec.curAscendClassName,
			level = b.characterLevel,
			passives_lost = before - points().used,
		}
	end)
end

function commands.get_stats(args)
	if not args.query then return { stats = object(displayedStats()), warnings = warnings() } end
	local stats = object()
	local function collect(output, prefix)
		for key, value in pairs(output or {}) do
			if type(value) == "number" and matches(prefix .. key, args.query) then
				stats[prefix .. key] = round(value)
			elseif key == "MainHand" or key == "OffHand" then
				collect(value, key .. ".")
			end
		end
	end
	local env = bld().calcsTab.mainEnv
	collect(env.player.output, "")
	collect(env.minion and env.minion.output, "Minion.")
	return { stats = stats }
end

local function sourceName(source)
	local b = bld()
	local kind, id = tostring(source):match("^(%a+):?(%d*)")
	local node = kind == "Tree" and b.spec.nodes[tonumber(id)]
	local item = kind == "Item" and b.itemsTab.items[tonumber(id)]
	return node and "Passive: " .. node.dn or item and "Item: " .. clean(item.name) or tostring(source)
end

function commands.explain_stat(args)
	local b = bld()
	-- Breakdowns are only produced for the skill selected on PoB's Calcs tab.
	local selected = b.calcsTab.input.skill_number
	b.calcsTab.input.skill_number = b.mainSocketGroup
	recalculate()
	b.calcsTab.input.skill_number = selected
	local actor = b.calcsTab.calcsEnv.player
	local result = { stat = args.stat, calculation = array(), modifiers = array() }
	local value = actor.output[args.stat]
	if type(value) == "number" then result.value = round(value) end
	local breakdown = actor.breakdown and (actor.breakdown[args.stat] or actor.breakdown.MainHand and actor.breakdown.MainHand[args.stat])
	for _, line in ipairs(type(breakdown) == "table" and breakdown or {}) do
		if type(line) == "string" and line ~= "" then result.calculation[#result.calculation + 1] = clean(line) end
	end
	local skill = actor.mainSkill
	local store = skill and skill.skillModList or actor.modDB
	for _, row in ipairs(store:Tabulate(nil, skill and skill.skillCfg, args.stat)) do
		local kind = type(row.value)
		if kind == "number" or kind == "boolean" then
			result.modifiers[#result.modifiers + 1] = {
				type = row.mod.type,
				value = kind == "number" and round(row.value) or row.value,
				source = sourceName(row.mod.source),
			}
		end
	end
	if result.value == nil and not result.modifiers[1] and not result.calculation[1] then
		fail("'%s' is neither a calculated stat nor an active modifier. Use get_stats with a query to find the exact name", args.stat)
	end
	return result
end

-- Passive tree -----------------------------------------------------------------------------------

-- Choosing an option renames the passive, so the name it is known by comes from the tree.
local function passiveName(node)
	return node.isMultipleChoiceVariant and bld().spec.tree.nodes[node.id].dn or node.dn
end

local function describeNode(node)
	local row = {
		id = node.id,
		name = passiveName(node),
		type = node.isQuestReward and "QuestReward" or node.isAttribute and "Attribute" or node.type,
		ascendancy = node.ascendancyName,
		stats = cleanLines(node.sd),
		allocated = node.alloc or nil,
		distance = not node.alloc and node.path and node.pathDist or nil,
	}
	if node.isMultipleChoiceVariant then
		local spec = bld().spec
		row.options = array()
		for i, option in ipairs(spec.tree.nodes[node.id].options) do
			row.options[i] = { option = i, name = option.dn, stats = cleanLines(option.sd) }
		end
		-- Until it is allocated the passive grants nothing, only the options above.
		row.chosen = node.alloc and spec.hashOverrides[node.id] and spec.hashOverrides[node.id].variantIndex or nil
		if not row.chosen then row.stats = nil end
	end
	return row
end

-- A node is relevant if it is on the main tree or in the chosen ascendancy.
local function isRelevant(spec, node)
	if node.type == "ClassStart" or node.type == "AscendClassStart" or not node.dn then return false end
	return not node.ascendancyName or node.ascendancyName == spec.curAscendClassBaseName or node.ascendancyName == spec.curAscendClassName
end

local function nodeDistance(node)
	return node.alloc and 0 or node.path and node.pathDist or 1000
end

function commands.search_passives(args)
	local spec, found = bld().spec, {}
	local kind = args.type and args.type:lower()
	local ascendancy
	if args.ascendancy then
		for id, entry in pairs(spec.tree.ascendNameMap) do
			if entry.ascendClass.name:lower() == args.ascendancy:lower() then ascendancy = id end
		end
		if not ascendancy then fail("Unknown ascendancy '%s'", args.ascendancy) end
	end
	for _, node in pairs(spec.nodes) do
		local relevant = isRelevant(spec, node)
		if ascendancy then
			relevant = node.type ~= "AscendClassStart" and node.ascendancyName == ascendancy
		end
		if relevant
			and (not kind or (node.type:lower() == kind and not node.isAttribute and not node.isQuestReward) or (kind == "questreward" and node.isQuestReward)
				or (kind == "attribute" and node.isAttribute) or (kind == "ascendancy" and node.ascendancyName))
			and (args.allocated == nil or (node.alloc and true or false) == args.allocated)
			and (not args.max_distance or nodeDistance(node) <= args.max_distance)
			and matches(node.dn .. " " .. table.concat(node.sd or {}, " "), args.query) then
			found[#found + 1] = node
		end
	end
	table.sort(found, function(a, b)
		local da, db = nodeDistance(a), nodeDistance(b)
		if da ~= db then return da < db end
		return a.id < b.id
	end)
	local total
	found, total = limited(found, args.limit)
	for i, node in ipairs(found) do found[i] = describeNode(node) end
	return { total = total, passives = found }
end

-- Finds a passive by id, or the nearest one with that name. Prefers one in the wanted allocation state.
local function findNode(spec, key, allocated)
	local id = tonumber(key)
	if id then return spec.nodes[id] or fail("No passive with id %s", tostring(key)) end
	local best, bestScore
	for _, node in pairs(spec.nodes) do
		if isRelevant(spec, node) and (node.dn:lower() == key:lower() or passiveName(node):lower() == key:lower()) then
			local score = nodeDistance(node) + ((node.alloc and true or false) == allocated and 0 or 10000)
			if not best or score < bestScore then best, bestScore = node, score end
		end
	end
	return best or fail("No passive named '%s'. Use search_passives to find it", key)
end

local attributeNames = { strength = 1, dexterity = 2, intelligence = 3 }

function commands.allocate_passives(args)
	return change(args, function()
		local b = bld()
		if (args.weapon_set or 0) > b.itemsTab:GetWeaponSetCount() then fail("This character has %d weapon sets", b.itemsTab:GetWeaponSetCount()) end
		local spec, allocated, before = b.spec, array(), {}
		for id in pairs(spec.allocNodes) do before[id] = true end
		local attribute = args.attribute and attributeNames[args.attribute:lower()]
		if args.attribute and not attribute then fail("attribute must be Strength, Dexterity or Intelligence") end
		local previousAttribute, previousMode = spec.attributeIndex, spec.allocMode
		spec.attributeIndex = attribute or previousAttribute
		spec.allocMode = args.weapon_set or 0
		local choices = copyTable(args.choices or {}, true)
		for _, key in ipairs(args.nodes) do
			local node = findNode(spec, key, false)
			local choice = choices[tostring(key)]
			if choice then
				choices[tostring(key)] = nil
				if not node.isMultipleChoiceVariant then fail("'%s' has no options to choose", node.dn) end
				local options = spec.tree.nodes[node.id].options
				if not options[choice] then fail("'%s' has %d options", passiveName(node), #options) end
				spec:SwitchVariantNode(node.id, options[choice].effectId)
			end
			if node.alloc then
				if attribute and node.isAttribute then
					spec:SwitchAttributeNode(node.id, attribute)
					spec:BuildAllDependsAndPaths()
				end
			else
				if not node.path then fail("'%s' (%d) cannot be reached from the current tree", node.dn, node.id) end
				spec:AllocNode(node)
				if not spec.nodes[node.id].alloc then fail("'%s' (%d) could not be allocated", node.dn, node.id) end
			end
		end
		spec.attributeIndex, spec.allocMode = previousAttribute, previousMode
		if next(choices) then fail("choices names '%s', which is not in nodes", (next(choices))) end
		local spent = 0
		for id, node in pairs(spec.allocNodes) do
			if not before[id] then
				allocated[#allocated + 1] = { id = id, name = node.dn, type = node.isQuestReward and "QuestReward" or node.type }
				if not node.isQuestReward then spent = spent + 1 end
			end
		end
		table.sort(allocated, function(x, y) return x.id < y.id end)
		return { allocated = allocated, points_spent = spent, points = points() }
	end)
end

function commands.deallocate_passives(args)
	return change(args, function()
		local spec = bld().spec
		local before = points()
		if args.all then
			spec:ResetNodes()
			spec:BuildAllDependsAndPaths()
		else
			if not args.nodes then fail("Give nodes, or all = true") end
			for _, key in ipairs(args.nodes) do
				local node = findNode(spec, key, true)
				if node.alloc then spec:DeallocNode(node) end
			end
		end
		local after = points()
		return { points_refunded = before.used - after.used, ascendancy_refunded = before.ascendancy_used - after.ascendancy_used, points = after }
	end)
end

function commands.rank_passives(args)
	local b = bld()
	local calcs, stat = b.calcsTab, findStat(args.stat)
	local depth = args.max_distance or 6
	local previous, previousDepth = calcs.powerStat, calcs.nodePowerMaxDepth
	calcs.powerStat, calcs.nodePowerMaxDepth = stat, depth
	local ok, err = pcall(function()
		calcs:PowerBuilder()
		if calcs.pathPowerQueue then calcs:PathPowerBuilder() end
	end)
	calcs.powerStat, calcs.nodePowerMaxDepth, calcs.pathPowerQueue = previous, previousDepth, nil
	if not ok then error(err, 0) end

	local ranked = {}
	for _, node in pairs(b.spec.nodes) do
		if (node.alloc and true or false) == (args.allocated or false) and isRelevant(b.spec, node) and not node.isQuestReward
			and node.power and node.power.singleStat and (node.alloc or nodeDistance(node) <= depth) then
			local cost = node.alloc and math.max(1, #(node.depends or {})) or math.max(1, nodeDistance(node))
			local gain = node.power.pathPower or node.power.singleStat
			if math.abs(gain) > 1e-9 or node.alloc then
				ranked[#ranked + 1] = { node = node, gain = gain, cost = cost, per_point = gain / cost }
			end
		end
	end
	-- An allocated passive reports the loss from removing it, so the ones cheapest to give up come first too.
	table.sort(ranked, function(x, y)
		if x.per_point ~= y.per_point then return x.per_point > y.per_point end
		return x.node.id < y.node.id
	end)
	local total
	ranked, total = limited(ranked, args.limit or 15)
	for i, entry in ipairs(ranked) do
		local row = describeNode(entry.node)
		row.points, row.change, row.change_per_point = entry.cost, round(entry.gain), round(entry.per_point)
		row.distance = nil
		ranked[i] = row
	end
	return { stat = stat.stat, current = round(data.powerStatList.GetFromOutput(calcs.mainOutput, stat)), note = ratingNote(stat.stat), total = total, passives = ranked }
end

-- Skills -----------------------------------------------------------------------------------------

local function isUsableGem(gem)
	local effect = gem.grantedEffect
	return effect and not gem.uniqueTriggered and not effect.fromItem and not effect.fromTree and not effect.hideFromSideBar
end

-- The highest gem level the character can use.
local function gemLevelFor(gem)
	local tab = bld().skillsTab
	local level, corrupted, corruptLevel = tab.defaultGemLevel, tab.defaultCorruptionState, tab.defaultCorruptionLevel
	tab.defaultGemLevel = "characterLevel"
	local best = tab:ProcessGemLevel(gem)
	tab.defaultGemLevel, tab.defaultCorruptionState, tab.defaultCorruptionLevel = level, corrupted, corruptLevel
	return best
end

local function findGem(name)
	local close = {}
	for _, gem in pairs(data.gems) do
		if isUsableGem(gem) then
			if gem.name:lower() == name:lower() then return gem end
			if matches(gem.name, name) then close[#close + 1] = gem.name end
		end
	end
	table.sort(close)
	close = limited(close, 10)
	fail("No gem named '%s'.%s", name, close[1] and " Did you mean: " .. table.concat(close, ", ") or " Use search_gems to find it")
end

local function findGroup(index)
	local groups = bld().skillsTab.socketGroupList
	return groups[index] or fail("There is no skill group %s; the build has %d", tostring(index), #groups)
end

local function canSupport(gem, group)
	for _, skill in ipairs(group.displaySkillList or {}) do
		if calcLib.canGrantedEffectSupportActiveSkill(gem.grantedEffect, skill) then return true end
	end
	return false
end

local function describeGemData(gem)
	return {
		name = gem.name,
		kind = gem.grantedEffect.support and "support" or "active",
		tags = gem.tagString,
		tier = gem.Tier,
		weapon = gem.weaponRequirements,
		attribute_weights = { str = gem.reqStr, dex = gem.reqDex, int = gem.reqInt },
		usable_level = gemLevelFor(gem),
		description = clean(gem.grantedEffect.description),
	}
end

function commands.search_gems(args)
	local group = args.supports_group and findGroup(args.supports_group)
	local found = {}
	for _, gem in pairs(data.gems) do
		if isUsableGem(gem) then
			local support = gem.grantedEffect.support or false
			local text = table.concat({ gem.name, gem.tagString or "", gem.weaponRequirements or "", gem.grantedEffect.description or "" }, " ")
			if (not args.kind or support == (args.kind == "support"))
				and (not group or (support and canSupport(gem, group)))
				and matches(text, args.query) then
				found[#found + 1] = gem
			end
		end
	end
	sortFound(found, args.query, function(a, b) return a.name < b.name end)
	local total
	found, total = limited(found, args.limit or 20)
	for i, gem in ipairs(found) do found[i] = describeGemData(gem) end
	return { total = total, gems = found }
end

function commands.get_gem(args)
	local gem = findGem(args.name)
	local result = describeGemData(gem)
	result.level = args.level or result.usable_level
	result.effects = array()
	local instance = { level = result.level, quality = args.quality or 0, gemData = gem, statSet = {}, enabled = true }
	for _, effect in ipairs(gem.grantedEffectList) do
		for _, statSet in ipairs(effect.statSets or {}) do
			local level = statSet.levels[result.level] or {}
			local base = effect.levels[result.level] or {}
			local damage = level.baseMultiplier or base.baseMultiplier
			local lines = data.describeStats(calcLib.buildSkillInstanceStats(instance, effect, statSet), statSet.statDescriptionScope)
			result.effects[#result.effects + 1] = {
				name = effect.name,
				part = statSet.label ~= "" and statSet.label ~= effect.name and statSet.label or nil,
				attack_damage_percent = damage and round(damage * 100) or nil,
				crit_chance = level.critChance or base.critChance,
				cooldown = base.cooldown,
				cost = base.cost and next(base.cost) and base.cost or nil,
				lines = cleanLines(lines),
			}
		end
	end
	return result
end

-- A gem the group already held keeps whatever the request leaves out, such as its corruption.
local function newGem(wanted, previous)
	local gem = findGem(wanted.name or fail("Every gem needs a name"))
	for i, held in ipairs(previous or {}) do
		if held.gemId == gem.id then
			table.remove(previous, i)
			held.level = wanted.level or held.level
			held.quality = wanted.quality or held.quality
			held.count = wanted.count or held.count
			if wanted.enabled ~= nil then held.enabled = wanted.enabled end
			if wanted.corrupted_level then
				held.corrupted, held.corruptLevel = true, wanted.corrupted_level
			end
			return held
		end
	end
	return {
		nameSpec = gem.name,
		gemId = gem.id,
		skillId = gem.grantedEffectId,
		level = wanted.level or gemLevelFor(gem),
		quality = wanted.quality or 0,
		count = wanted.count or 1,
		enabled = wanted.enabled ~= false,
		enableGlobal1 = true,
		enableGlobal2 = true,
		corrupted = wanted.corrupted_level ~= nil,
		corruptLevel = wanted.corrupted_level or 0,
		statSet = {},
		statSetCalcs = {},
		skillMinionSkillStatSetIndexLookup = {},
		skillMinionSkillStatSetIndexLookupCalcs = {},
	}
end

function commands.set_skill_group(args)
	return change(args, function()
		local b = bld()
		local tab = b.skillsTab
		local index = args.group or #tab.socketGroupList + 1
		local group
		if args.group then
			group = findGroup(index)
		else
			if not args.gems then fail("A new skill group needs gems") end
			group = { label = "", enabled = true, gemList = {}, mainActiveSkill = 1, mainActiveSkillCalcs = 1 }
			tab.socketGroupList[index] = group
		end
		if args.gems then
			local previous = copyTable(group.gemList, true)
			-- The skill in a granted group comes from the item or passive; only its supports can be chosen.
			local granted = group.source and previous[1]
			wipeTable(group.gemList)
			group.gemList[1] = granted or nil
			for i, wanted in ipairs(args.gems) do
				if not granted then
					group.gemList[i] = newGem(wanted, previous)
				elseif i > 1 or (wanted.name or ""):lower() ~= clean(granted.nameSpec):lower() then
					local gem = newGem(wanted, previous)
					if not findGem(wanted.name).grantedEffect.support then
						fail("%s is granted by %s, so its group can only take support gems", clean(granted.nameSpec), clean(group.source))
					end
					group.gemList[#group.gemList + 1] = gem
				end
			end
		end
		if args.label then group.label = args.label end
		if args.enabled ~= nil then group.enabled = args.enabled end
		if args.include_in_full_dps ~= nil then group.includeInFullDPS = args.include_in_full_dps end
		if args.weapon_sets then
			if tab:IsSocketGroupWeaponSetLocked(group) then
				fail("%s comes from %s, so it is used in that weapon's set", clean(group.gemList[1].nameSpec), clean(group.source))
			end
			local count, chosen = b.itemsTab:GetWeaponSetCount(), {}
			for _, set in ipairs(args.weapon_sets) do
				if set < 1 or set > count or set % 1 ~= 0 then fail("weapon_sets must be from 1 to %d for this character", count) end
				chosen[set] = true
			end
			for set = 1, 3 do group["set" .. set] = chosen[set] or false end
		end
		tab:ProcessSocketGroup(group)
		if args.main then b.mainSocketGroup = index end
		recalculate()
		-- Recalculating can reorder the list when items grant skills, so look the group up again.
		for i, candidate in ipairs(tab.socketGroupList) do
			if candidate == group then index = i end
		end
		local described = describeGroups()[index]
		for i, gem in ipairs(group.gemList) do
			if gem.gemData and gem.gemData.grantedEffect.support and not canSupport(gem.gemData, group) then
				described.gems[i].warning = "does not support any active skill in this group"
			end
		end
		return { group = described }
	end)
end

function commands.remove_skill_group(args)
	return change(args, function()
		local b = bld()
		local group = findGroup(args.group)
		if group.source then fail("Group %d is granted by %s and cannot be removed", args.group, clean(group.source)) end
		table.remove(b.skillsTab.socketGroupList, args.group)
		if b.mainSocketGroup > args.group then b.mainSocketGroup = b.mainSocketGroup - 1 end
		b.mainSocketGroup = math.max(1, math.min(b.mainSocketGroup, #b.skillsTab.socketGroupList))
		recalculate()
		return { skills = describeGroups() }
	end)
end

function commands.set_main_skill(args)
	return change(args, function()
		local b = bld()
		local group = findGroup(args.group)
		b.mainSocketGroup = args.group
		if args.active_skill then
			local skills = group.displaySkillList or {}
			if not skills[args.active_skill] then fail("Group %d has %d active skills", args.group, #skills) end
			group.mainActiveSkill = args.active_skill
		end
		recalculate()
		local effect = b.calcsTab.mainEnv.player.mainSkill.activeEffect
		local granted, instance = effect.grantedEffect, effect.srcInstance
		local parts, sets = granted.parts or {}, granted.statSets or {}
		if (args.part or args.stat_set or args.stages) and not instance then fail("%s has no options to choose", granted.name) end
		if args.part then
			if not parts[args.part] then fail("%s has %d parts", granted.name, #parts) end
			instance.skillPart = args.part
		end
		if args.stat_set then
			if not sets[args.stat_set] then fail("%s has %d stat sets", granted.name, #sets) end
			instance.statSet = instance.statSet or {}
			instance.statSet[granted.id] = args.stat_set
		end
		if args.stages then instance.skillStageCount = args.stages end
		local result = { main_skill = granted.name, parts = array(), stat_sets = array() }
		for i, part in ipairs(parts) do result.parts[i] = part.name end
		for i, set in ipairs(sets) do result.stat_sets[i] = set.label ~= "" and set.label or granted.name end
		return result
	end)
end

function commands.rank_supports(args)
	local b = bld()
	local stat = findStat(args.stat or (isRatedPerUse() and "TotalDPS" or "CombinedDPS"))
	local index = args.group or b.mainSocketGroup
	local group = findGroup(index)
	if index ~= b.mainSocketGroup and stat.stat ~= "FullDPS" then
		fail("Stats are calculated for the main skill group (%d). Call set_main_skill for group %d first, or rank by FullDPS", b.mainSocketGroup, index)
	end
	if not (group.displaySkillList and group.displaySkillList[1]) then fail("Group %d has no active skill to support", index) end

	local slot, removed = #group.gemList + 1, nil
	if args.replace then
		for i, gem in ipairs(group.gemList) do
			if clean(gem.nameSpec):lower() == args.replace:lower() then slot, removed = i, gem end
		end
		if not removed then fail("Group %d has no gem named '%s'", index, args.replace) end
	end
	local present, candidates, ranked = {}, {}, {}
	for _, gem in ipairs(group.gemList) do present[gem.gemId or ""] = true end
	for _, gem in pairs(data.gems) do
		if isUsableGem(gem) and gem.grantedEffect.support and not present[gem.id] and canSupport(gem, group) then
			candidates[#candidates + 1] = gem
		end
	end

	local state = snapshot()
	local calc, base = b.calcsTab:GetMiscCalculator()
	local current = data.powerStatList.GetFromOutput(base, stat)
	local ok, err = pcall(function()
		for _, gem in ipairs(candidates) do
			group.gemList[slot] = newGem({ name = gem.name })
			b.skillsTab:ProcessSocketGroup(group)
			local value = data.powerStatList.GetFromOutput(calc(nil, stat.stat == "FullDPS", nil, not stat.requiresEHP), stat)
			ranked[#ranked + 1] = { name = gem.name, tags = gem.tagString, value = value, change = value - current, description = clean(gem.grantedEffect.description) }
		end
	end)
	restore(state)
	if not ok then error(err, 0) end
	table.sort(ranked, function(x, y)
		if x.value ~= y.value then return x.value > y.value end
		return x.name < y.name
	end)
	local total
	ranked, total = limited(ranked, args.limit or 12)
	for _, row in ipairs(ranked) do
		row.change_percent = current ~= 0 and round(row.change / current * 100) or nil
		row.value, row.change = round(row.value), round(row.change)
	end
	return { group = index, stat = stat.stat, current = round(current), replacing = removed and clean(removed.nameSpec) or nil, note = ratingNote(stat.stat), compatible = total, supports = ranked }
end

-- Items ------------------------------------------------------------------------------------------

local function findSlot(name)
	local names = {}
	for _, slot in ipairs(bld().itemsTab.orderedSlots) do
		if slot.slotName:lower() == name:lower() then
			if slot.inactive then fail("Slot '%s' is not available; allocate its jewel socket first", slot.slotName) end
			return slot
		end
		if not slot.inactive and not slot.slotName:match("Jewel Socket") then names[#names + 1] = slot.slotName end
	end
	fail("No slot named '%s'. Slots: %s", name, table.concat(names, ", "))
end

local function parseItem(raw)
	local item = new("Item"):Item(raw)
	if not item.base then
		fail("The item's base type was not recognised. Use PoB item text: 'Rarity: RARE', then a name, the base type, then one modifier per line")
	end
	item:NormaliseQuality()
	item:BuildModList()
	return item
end

local modLineLists = { "enchantModLines", "runeModLines", "implicitModLines", "explicitModLines" }

-- Modifier lines PoB could not fully parse, and so leaves out of its calculations.
local function unsupportedLines(item)
	local lines = array()
	for _, list in ipairs(modLineLists) do
		for _, mod in ipairs(item[list] or {}) do
			if (mod.extra or not mod.modList) and item:CheckModLineVariant(mod) then lines[#lines + 1] = clean(mod.line) end
		end
	end
	return lines
end

local function findUnique(name)
	for _, item in pairs(main.uniqueDB.list) do
		if item.name:lower() == name:lower() or (item.title and item.title:lower() == name:lower()) then return item end
	end
	fail("No unique named '%s'. Use search_items to find it", name)
end

local function resolveItem(args)
	if args.unique then return parseItem(findUnique(args.unique):BuildRaw()) end
	if not args.text then fail("Give either text or unique") end
	return parseItem(args.text)
end

local function resolveSlot(item, name)
	local tab = bld().itemsTab
	if name then
		local slot = findSlot(name)
		if not tab:IsItemValidForSlot(item, slot.slotName) then fail("%s (%s) cannot go in %s", clean(item.name), item.type, slot.slotName) end
		return slot
	end
	local occupied
	for _, slot in ipairs(tab.orderedSlots) do
		if not slot.inactive and slot:IsShown() and tab:IsItemValidForSlot(item, slot.slotName) then
			if slot.selItemId == 0 then return slot end
			occupied = occupied or slot
		end
	end
	return occupied or fail("%s (%s) does not fit any available slot", clean(item.name), item.type)
end

function commands.equip_item(args)
	return change(args, function()
		local tab = bld().itemsTab
		local item = resolveItem(args)
		local slot = resolveSlot(item, args.slot)
		local replaced = tab.items[slot.selItemId]
		tab:AddItem(item, true)
		slot:SetSelItemId(item.id)
		if slot.controls.activate then
			slot.active = args.active ~= false
			slot.controls.activate.state = slot.active
			tab.activeItemSet[slot.slotName].active = slot.active
		end
		tab:PopulateSlots()
		recalculate()
		if slot.selItemId ~= item.id then fail("%s could not be equipped in %s with the current gear", clean(item.name), slot.slotName) end
		return { slot = slot.slotName, equipped = clean(item.name), replaced = replaced and clean(replaced.name) or nil, unsupported_modifiers = unsupportedLines(item) }
	end)
end

function commands.unequip_item(args)
	return change(args, function()
		local tab, slot = bld().itemsTab, findSlot(args.slot)
		local item = tab.items[slot.selItemId] or fail("%s is already empty", slot.slotName)
		slot:SetSelItemId(0)
		tab:PopulateSlots()
		return { slot = slot.slotName, removed = clean(item.name) }
	end)
end

function commands.get_item(args)
	local item
	if args.unique then
		item = findUnique(args.unique)
	elseif args.slot then
		local slot = findSlot(args.slot)
		item = bld().itemsTab.items[slot.selItemId] or fail("%s is empty", slot.slotName)
	else
		fail("Give either slot or unique")
	end
	return { name = clean(item.name), base = item.baseName, level_requirement = item.requirements and item.requirements.level, text = item:BuildRaw(), unsupported_modifiers = unsupportedLines(item) }
end

-- Some bases list every implicit they can roll, one per variant; the full list runs to pages.
local function baseImplicit(base)
	local lines = {}
	for line in (base.implicit or ""):gmatch("[^\n]+") do lines[#lines + 1] = line end
	if #lines <= 4 then return base.implicit end
	local shown = {}
	for i = 1, 3 do shown[i] = clean((lines[i]:gsub("{[^}]*}", ""))) end
	return string.format("%s\n(and %d more possible implicits)", table.concat(shown, "\n"), #lines - 3)
end

local function describeBase(name, base)
	local properties = object()
	for _, group in ipairs({ base.weapon or {}, base.armour or {}, base.flask or {}, base.charm or {} }) do
		for key, value in pairs(group) do
			if type(value) == "number" then properties[key] = round(value) end
		end
	end
	return { name = name, type = base.type, subtype = base.subType, requires = object(copyTable(base.req or {})), implicit = baseImplicit(base), properties = properties }
end

function commands.search_items(args)
	local found = {}
	local function consider(entry, kind, level, text)
		if (not args.type or kind:lower() == args.type:lower()) and level <= (args.max_level or 100) and matches(text, args.query) then
			entry.level = level
			found[#found + 1] = entry
		end
	end
	if args.kind == "base" then
		for id, base in pairs(data.itemBases) do
			local name = base.name or id
			if not base.hidden then
				consider({ name = name, make = function() return describeBase(name, base) end }, base.type, base.req and base.req.level or 0,
					table.concat({ name, base.type, base.subType or "", base.implicit or "" }, " "))
			end
		end
	else
		for _, item in pairs(main.uniqueDB.list) do
			local lines = {}
			for _, list in ipairs(modLineLists) do
				for _, mod in ipairs(item[list] or {}) do
					if item:CheckModLineVariant(mod) then lines[#lines + 1] = clean(mod.line) end
				end
			end
			local name, level = item.title or item.name, item.requirements and item.requirements.level or 0
			consider({ name = name, make = function()
				return { name = name, base = item.baseName, type = item.type, level = level, modifiers = array(lines) }
			end }, item.type, level, item.name .. " " .. item.type .. " " .. table.concat(lines, " "))
		end
	end
	sortFound(found, args.query, function(a, b)
		if a.level ~= b.level then return a.level > b.level end
		return a.name < b.name
	end)
	local total
	found, total = limited(found, args.limit or 15)
	for i, entry in ipairs(found) do found[i] = entry.make() end
	return { total = total, items = found }
end

function commands.search_affixes(args)
	local base
	for id, candidate in pairs(data.itemBases) do
		local name = candidate.name or id
		if name:lower() == args.base:lower() then base = name end
	end
	if not base then fail("No base type named '%s'. Use search_items with kind 'base'", args.base) end
	local item = parseItem("Rarity: RARE\nAffix Search\n" .. base)
	local groups = {}
	for _, mod in pairs(item.affixes or {}) do
		if (mod.type == "Prefix" or mod.type == "Suffix") and mod.level <= (args.item_level or 100) and item:GetModSpawnWeight(mod) > 0 then
			local text = table.concat(mod, " / ")
			if matches(mod.type .. " " .. text, args.query) then
				local key = mod.type .. "|" .. (mod.group or "") .. "|" .. text:gsub("[%d%.%-%(%)]+", "#")
				local group = groups[key] or { tiers = 0, level = -1 }
				group.tiers = group.tiers + 1
				if mod.level > group.level then
					group.type, group.level, group.best = mod.type, mod.level, text
				end
				groups[key] = group
			end
		end
	end
	local found = {}
	for _, group in pairs(groups) do found[#found + 1] = group end
	table.sort(found, function(a, b)
		if a.type ~= b.type then return a.type < b.type end
		return a.best < b.best
	end)
	local total
	found, total = limited(found, args.limit or 60)
	return { base = base, prefix_limit = item.prefixes and item.prefixes.limit or 3, suffix_limit = item.suffixes and item.suffixes.limit or 3, total = total, affixes = found }
end

function commands.rank_uniques(args)
	local b = bld()
	local stat, slot = findStat(args.stat), findSlot(args.slot)
	local calc, base = b.calcsTab:GetMiscCalculator()
	local current, ranked = data.powerStatList.GetFromOutput(base, stat), {}
	for _, item in pairs(main.uniqueDB.list) do
		local level = item.requirements and item.requirements.level or 0
		if level <= b.characterLevel and b.itemsTab:IsItemValidForSlot(item, slot.slotName) then
			local output = calc({ repSlotName = slot.slotName, repItem = item }, stat.stat == "FullDPS", nil, not stat.requiresEHP)
			ranked[#ranked + 1] = { name = item.title or item.name, base = item.baseName, value = data.powerStatList.GetFromOutput(output, stat) }
		end
	end
	table.sort(ranked, function(x, y)
		if x.value ~= y.value then return x.value > y.value end
		return x.name < y.name
	end)
	local total
	ranked, total = limited(ranked, args.limit or 10)
	for _, row in ipairs(ranked) do
		row.change, row.value = round(row.value - current), round(row.value)
	end
	return { slot = slot.slotName, stat = stat.stat, current = round(current), note = ratingNote(stat.stat), considered = total, uniques = ranked }
end

-- Configuration ----------------------------------------------------------------------------------

local configOptions = require("Modules.ConfigOptions")

local function activeConfig()
	local tab = bld().configTab
	return tab.configSets[tab.activeConfigSetId], tab
end

local function configLabel(option)
	local label = type(option.label) == "string" and option.label or option.var
	return (clean(label):gsub(":$", ""))
end

local function optionDefault(option)
	if option.defaultIndex then return option.list[option.defaultIndex].val end
	return option.defaultState
end

local function describeOption(option)
	local config, tab = activeConfig()
	local control = tab.varControls[option.var]
	local shown = true
	if control then
		local ok, result = pcall(control.IsShown, control)
		shown = ok and result and true or false
	end
	local row = {
		name = option.var,
		label = configLabel(option),
		type = option.type,
		value = config.input[option.var],
		default = config.placeholder[option.var],
		relevant = shown,
		help = type(option.tooltip) == "string" and clean(option.tooltip) or nil,
	}
	if option.type == "list" then
		row.options = array()
		for i, entry in ipairs(option.list) do row.options[i] = { value = entry.val, label = clean(entry.label) } end
	end
	return row
end

function commands.search_config(args)
	local found = {}
	for _, option in ipairs(configOptions) do
		if option.var and option.var ~= "customMods" and matches(option.var .. " " .. configLabel(option), args.query) then
			local row = describeOption(option)
			local changed = row.value ~= nil and row.value ~= optionDefault(option)
			if args.query or changed or (args.relevant_only and row.relevant) then found[#found + 1] = row end
		end
	end
	local total
	found, total = limited(found, args.limit or 30)
	local custom = array()
	for _, block in ipairs(activeConfig().customModsList or {}) do
		if block.text and block.text:match("%S") then custom[#custom + 1] = block.text end
	end
	return { total = total, options = found, custom_modifiers = custom }
end

local function parseConfigValue(option, value)
	if value == json.null then return optionDefault(option) end
	if option.type == "check" then
		if type(value) ~= "boolean" then fail("%s needs true or false", option.var) end
	elseif option.type == "list" then
		local choices = {}
		for _, entry in ipairs(option.list) do
			if entry.val == value or clean(entry.label) == value then return entry.val end
			choices[#choices + 1] = tostring(entry.val)
		end
		fail("%s must be one of: %s", option.var, table.concat(choices, ", "))
	elseif option.type ~= "text" and type(value) ~= "number" then
		fail("%s needs a number", option.var)
	end
	return value
end

function commands.set_config(args)
	return change(args, function()
		local config, tab = activeConfig()
		for name, value in pairs(args.values or {}) do
			local option
			for _, candidate in ipairs(configOptions) do
				if candidate.var == name then option = candidate end
			end
			if not option then fail("No configuration option named '%s'. Use search_config to find it", name) end
			config.input[name] = parseConfigValue(option, value)
		end
		local unsupported = array()
		if args.custom_modifiers then
			config.customModsList = { { title = "Default", enabled = true, text = args.custom_modifiers } }
			for line in args.custom_modifiers:gmatch("[^\n]+") do
				if line:match("%S") then
					local mods, extra = modLib.parseMod(line:match("^%s*(.-)%s*$"))
					if not mods or extra then unsupported[#unsupported + 1] = line end
				end
			end
		end
		tab:UpdateControls()
		tab:BuildModList()
		return { unsupported_modifiers = unsupported }
	end)
end

-- Build planner files ----------------------------------------------------------------------------

local BuildExportPoE2 = require("Modules.BuildExportPoE2")

-- The planner entries active at a level. Their intervals are dropped so PoB's importer, which keeps only
-- the entries that last longest, keeps all of them.
local function plannerAt(list, level)
	local out = {}
	for _, entry in ipairs(type(list) == "table" and list or {}) do
		if type(entry) == "string" then entry = { id = entry } end
		if type(entry) == "table" then
			local interval = type(entry.level_interval) == "table" and entry.level_interval or {}
			if level >= (tonumber(interval[1]) or 1) and level <= (tonumber(interval[2]) or 100) then
				local copy = copyTable(entry)
				copy.level_interval = nil
				if copy.support_skills then copy.support_skills = plannerAt(copy.support_skills, level) end
				out[#out + 1] = copy
			end
		end
	end
	return out
end

-- Opens a Path of Exile 2 BuildPlanner (.build) file with PoB's own importer: its passives and gems.
function commands.load_planner(args)
	local planner, _, decodeError = json.decode(args.text, 1, nil)
	if type(planner) ~= "table" then fail("Not a .build file: %s", tostring(decodeError or "not a JSON object")) end
	if args.level then
		planner = { name = planner.name, ascendancy = planner.ascendancy,
			passives = plannerAt(planner.passives, args.level), skills = plannerAt(planner.skills, args.level) }
	end
	local state, report = snapshot(), nil
	local ok, err = pcall(function()
		main:SetMode("BUILD", false, type(planner.name) == "string" and planner.name or args.name)
		__frame()
		local b = bld()
		if args.level then applyCharacter({ level = args.level }) end
		local unknownPassives, disconnected, foundAscendancy = BuildExportPoE2.ImportTree(b.spec, planner)
		local unknownGems = BuildExportPoE2.ImportSkills(b.skillsTab, b.skillsTab.skillSets[b.skillsTab.activeSkillSetId], planner)
		recalculate()
		-- The format has no gem levels: use the highest the character can use, as set_skill_group does.
		for _, group in ipairs(b.skillsTab.socketGroupList) do
			for _, gem in ipairs(group.gemList) do
				if gem.gemData and not gem.gemData.grantedEffect.support then gem.level = gemLevelFor(gem.gemData) end
			end
			b.skillsTab:ProcessSocketGroup(group)
		end
		recalculate()
		report = {
			unknown_passives = array(unknownPassives),
			unknown_gems = array(unknownGems),
			disconnected_passives = disconnected > 0 and disconnected or nil,
			class_guessed_from_tree = not foundAscendancy or nil,
		}
	end)
	if not ok then
		restore(state)
		error(err, 0)
	end
	undoStack = {}
	local result = commands.get_build()
	result.planner = report
	return result
end

-- Entry point ------------------------------------------------------------------------------------

function __dispatch(name, encoded)
	local args = json.decode(encoded, 1, json.null)
	for key, value in pairs(args) do
		if value == json.null then args[key] = nil end
	end
	local command = commands[name] or fail("Unknown command '%s'", name)
	local result, trace
	local ok, err = xpcall(function() result = command(args) end, function(e)
		trace = debug.traceback(tostring(e), 2)
		return e
	end)
	if not ok then
		__log(trace)
		error(clean(err), 0)
	end
	return json.encode(result)
end
