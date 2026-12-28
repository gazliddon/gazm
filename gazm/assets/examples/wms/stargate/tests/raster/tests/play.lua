local run = dofile("../machine.lua")
local first_colour
run("raster_frames", function(frame, s, controls, check, mem)
    local screen = manager.machine.screens[":screen"]
    check("band overflow", s.dropped, 0)
    check("palette phase", s.hue, math.floor(frame / 4) % 12)
    if frame == 8 then
        check("normal pressure", s.pressure, 0)
        first_colour = screen:pixel(18, 27)
        controls.up:set_value(1)
    elseif frame == 20 then
        check("overload", s.pressure, 4)
        check("rail pixels unchanged", 0x091b, 0x44)
        if first_colour == screen:pixel(18, 27) then error("Palette did not rotate") end
        if mem:read_u16(s.parked) == 0 then error("No optional object parked") end
    elseif frame == 24 then
        controls.up:clear_value()
    elseif frame == 40 then
        check("recovery", s.pressure, 0)
        check("parked head high", s.parked, 0)
        check("parked head low", s.parked + 1, 0)
    elseif frame == 160 then
        if mem:read_u16(s.sleepers) == 0 then error("No offscreen objects sleeping") end
    elseif frame == 268 then
        return "268 frames, colour cycling, overload, recovery, sleep and clock wrap"
    end
end)
