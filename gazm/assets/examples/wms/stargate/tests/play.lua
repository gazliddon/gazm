local run = dofile("tests/machine.lua")
run("pace", function(frame, symbols, controls, check)
    local paddle_y, pulse_x = symbols.paddle_y, symbols.pulse_x
    local score, lamp_origin = symbols.score, symbols.lamp_origin
    local paddle_pixel = symbols.paddle_x * symbols.stride + symbols.initial_y
    local up, down = controls.up, controls.down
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
        return "244 frames, Up, Down, catch, miss and score pixels"
    end
end)
