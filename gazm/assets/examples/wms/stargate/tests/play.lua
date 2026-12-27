-- The runner exports the main target's symbols. Expected outcomes stay independent.
local symbols = {}
for line in io.lines(assert(os.getenv("GAZM_TEST_SYMBOLS"))) do
    local name, value = line:match("^::([%w_]+)%s+(-?%d+)$")
    if name then symbols[name] = tonumber(value) end
end
local paddle_y, pulse_x = symbols.paddle_y, symbols.pulse_x
local score, pace = symbols.score, symbols.pace
local paddle_pixel = symbols.paddle_x * symbols.stride + symbols.initial_y
local lamp_origin = symbols.lamp_origin
local mem = manager.machine.devices[":maincpu"].spaces["program"]
local ports = manager.machine.ioport.ports
local up = ports[":IN1"].fields["P1 Up"]
local down = ports[":IN0"].fields["P1 Down"]
local frame, done = 0, false

local function check(label, address, expected)
    local actual = mem:read_u8(address)
    if actual ~= expected and not done then
        print(string.format("FAIL frame %d %s [$%04x] expected %d got %d",
            frame, label, address, expected, actual))
        done = true
    end
end

local function smoke_test()
    if frame == 10 then
        check("paddle Y", paddle_y, 116)
        check("pulse X", pulse_x, 130)
        up:set_value(1)
    elseif frame == 15 then
        up:clear_value()
    elseif frame == 20 then
        check("after Up", paddle_y, 106)
        down:set_value(1)
    elseif frame == 25 then
        down:clear_value()
    elseif frame == 30 then
        check("after Down", paddle_y, 116)
        check("paddle pixels", paddle_pixel, 0x22)
    elseif frame == 121 then
        check("before catch", score, 0)
    elseif frame == 122 then
        check("catch", score, 1)
        check("lit lamp", lamp_origin, 0x44)
    elseif frame == 244 then
        check("miss", score, 0)
        check("dim lamp", lamp_origin, 0x11)
        if not done then print("PASS 244 frames, Up, Down, catch, miss and score pixels") end
        done = true
    end
end

-- Input changes happen after the game tick. Overlapping holds share a control.
local controls = {up = up, down = down}
local holds, checks, captures = {}, {}, {}
local limit
local function load_scenario(path)
    for line in io.lines(path) do
        local op, a, b, c = line:match("^(%w+) (%S+) ?(%d*) ?(%d*)$")
        if op == "frames" then
            limit = tonumber(a)
        elseif op == "input" then
            assert(controls[a], "Unknown control " .. a)
            table.insert(holds, {control = a, start = tonumber(b), stop = tonumber(c)})
        elseif op == "expect" then
            local address = assert(symbols[a], "Unknown symbol " .. a)
            assert(address >= 0 and address <= 0xffff, "Invalid address for " .. a)
            table.insert(checks, {name = a, address = address, value = tonumber(b), at = tonumber(c)})
        elseif op == "snapshot" then
            captures[tonumber(a)] = true
        else
            error("Invalid scenario line " .. line)
        end
    end
    assert(limit, "Missing frame count")
end

local function custom_test()
    local active = {}
    for _, hold in ipairs(holds) do
        if frame >= hold.start and frame < hold.stop then active[hold.control] = true end
    end
    for name, field in pairs(controls) do
        if active[name] then field:set_value(1) else field:clear_value() end
    end
    if captures[frame] then
        local file = string.format("frame-%04d.png", frame)
        local err = manager.machine.screens[":screen"]:snapshot(file)
        if err then error("Saving " .. file .. " failed: " .. tostring(err)) end
        print("SNAP build/snap/" .. file)
    end
    for _, test in ipairs(checks) do
        if test.at == frame then check(test.name, test.address, test.value) end
    end
    if frame == limit and not done then
        print("PASS frames=" .. frame)
        done = true
    end
end

local scenario = os.getenv("GAZM_TEST_SCENARIO")
if scenario then
    local ok, err = pcall(load_scenario, scenario)
    if not ok then
        print("FAIL " .. err)
        manager.machine:exit()
        return
    end
end

-- Keep the subscription alive across Lua garbage collections.
signal_run_test = emu.add_machine_frame_notifier(function()
    if done then return end
    if frame == 0 and mem:read_u8(pace) ~= 1 then return end
    frame = frame + 1
    check("game clock", pace, frame % 256)
    if scenario then
        local ok, err = pcall(custom_test)
        if not ok then
            print("FAIL " .. err)
            done = true
        end
        if done then manager.machine:exit() end
    else
        smoke_test()
    end
end)
