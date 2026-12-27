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

-- Keep the subscription alive across Lua garbage collections.
signal_run_test = emu.add_machine_frame_notifier(function()
    if done then return end
    local tick = mem:read_u8(pace)
    if frame == 0 and tick ~= 1 then return end
    frame = frame + 1
    check("game clock", pace, frame)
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
end)
