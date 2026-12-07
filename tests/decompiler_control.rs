use hvk_tool::{bytecode, compiler::codegen, decompiler};

fn roundtrip(source: &str) {
    let target = codegen::compile(source.as_bytes(), "test.lua").unwrap();
    let recovered =
        decompiler::decompile(&target, "test.lua").unwrap_or_else(|e| panic!("{source}: {e}"));
    let rebuilt = codegen::compile(recovered.as_bytes(), "test.lua").unwrap();
    assert_eq!(
        bytecode::write(&target).unwrap(),
        bytecode::write(&rebuilt).unwrap()
    );
}

#[test]
fn while_boolean_graphs_recompile_exactly() {
    for source in [
        "while a or b do f() end",
        "while (a or b) and (c or d) do f() end",
        "while a and b or c and d do f() end",
        "while f() or g() do h() end",
        "local a,b,c,flag,other=... while (c>=a and a~=b) and (c>=a and a==c) do a=f() if flag or flag then break end b=b+1 end return a,b",
        "local a,b,c=... while (a<b or b<c) and a~=c do a=a+1 if b then break end end return a",
    ] {
        roundtrip(source);
    }
}

#[test]
fn overlapping_parallel_assignments_recompile_exactly() {
    for source in [
        "local a,b,c=... local t={a,b,[c]=f(),field=g()} t[a],a=a,t[b] return t,a",
        "local t,i={},1 t[i],i=i,i+1 local a,b,c=... a,b,c=b,c,a t,a=a,t return t,a,b,c",
        "local a,b,c=... a,b,c=b,c,a return a,b,c",
        "local t,a=... t[a],a=a,t[a] return t,a",
    ] {
        roundtrip(source);
    }
}

#[test]
fn full_pc_control_flow_regressions_recompile_exactly() {
    for source in [
        "if a then if b and c then end end",
        "for i=1,10 do if a then if b==0 then f() elseif b==1 then g() elseif b>1 then end end end",
        "if false then f() else g() end",
        "if a then local x,y,z=f(),1,2 if false then x=3 f(x) else local b=g() h(b) end h(x,y,z) end",
        "local i=1 repeat local x=f(i) if x~=nil and x~='' then g(x) i=i+1 else break end until x==nil or x==''",
        "repeat f() until a or b",
        "repeat f() until a or b and c",
        "local a,b,c=f(),g(),h() local x=(a or obj[key]) and c return x",
        "local x for i=1,10 do local y=f(i) if y~=nil then if x==nil then x=y else x=x and y end else g() end end return x",
        "local x for i=1,10 do local y=f(i) if y~=nil then if x==nil then x=not y else x=x and not y end else g() end end return x",
    ] {
        roundtrip(source);
    }
}

#[test]
fn comparison_values_recompile_exactly() {
    for source in [
        "return a == b",
        "return a ~= b",
        "return a < b",
        "return a <= b",
        "return a > b",
        "return a >= b",
        "return not (a < b)",
        "local x=a==b return x",
        "x=a==b",
        "f(a==b)",
        "return function(x) return x==y end",
        "local x,y=1,2 x,y=f() g() return x,y",
        "a,b=f() g()",
        "obj.r,obj.g,obj.b=f() g()",
        "local a,b={},{} a.x,b.y=f() g()",
        "local x=1 return function() x,y=f() end",
        "for i=1,10 do if a then if b then f() end break end end",
        "return function(a,b) a,b=f() g() return a,b end",
        "local x=a if not x then x=f() end g(x)",
    ] {
        roundtrip(source);
    }
}

#[test]
fn mixed_boolean_conditions_recompile_exactly() {
    for source in [
        "if a and b then f() end",
        "if a or b then f() end",
        "if a and b or c then f() else g() end",
        "if a or b and c then f() end",
        "if (a or b) and c then f() end",
        "if f() or g() then h() end",
        "if a==b or c<d then f() end",
        "if a==b then local x=f() if x~='remote' then obj:f() obj:g() end end",
        "if a then if b then f() end else g() end",
        "if a then if b then f() else g() end else h() end",
        "if a then while b do f() end end g()",
        "if a then for k,v in pairs(t) do f(k,v) end end g()",
    ] {
        roundtrip(source);
    }
}

#[test]
fn short_circuit_values_recompile_exactly() {
    for source in [
        "return a or b",
        "return a and b",
        "return a and b or c",
        "return a or b and c",
        "return (a or b) and c",
        "return f() and g() or h()",
        "return a==b or c<d",
        "f(a and b or c)",
        "x=a and b or c",
        "local x=1 x=a and b or c return x",
        "return function(x) x=a or b return x end",
        "return function(x) x=a and x return x end",
        "return function(x) x=a or x return x end",
        "return a and true or b",
        "return a and false or b",
        "return false and a or b",
        "return a or true",
        "return a and false",
    ] {
        roundtrip(source);
    }
}

#[test]
fn evaluation_order_and_branch_scope_recompile_exactly() {
    for source in [
        "local popup=obj:openPopup('name',arg.controller) obj.connectingPopup=popup",
        "local kind=get() local value=CoD.settings[index][kind] return value",
        "local t={} local value=f() t[g()]=value",
        "if a then local x=f() local y=g() local z=h() use(x,y,z) if check()==1 then local score=tonumber(get()) if score~=nil and score>0 then action(score) end end else for i=1,3 do action(i) end end",
        "return function(x,y) local a=f() local b=g() if z then if not a then a=not b or h(x,y) end else if not a then a=not b end end return a end",
        "while a do x=x+1 if b then x=0 end end",
    ] {
        roundtrip(source);
    }
}

#[test]
fn while_and_repeat_loops_recompile_exactly() {
    for source in [
        "while x do f() end",
        "while not x do f() end",
        "while f() do g() end",
        "while x<10 do x=x+1 end",
        "while true do f() end",
        "while true do if x then break end f() end",
        "while x do if y then break end f() end",
        "while x do while y do f() end end",
        "local x=0 while x<10 do x=x+1 end return x",
        "while x do local y=1 f=function() return y end end",
        "while x do for i=1,10 do f(i) end end",
        "repeat f() until x",
        "repeat f() until not x",
        "repeat x=x+1 until x>10",
        "repeat local x=f() g(x) until x",
        "repeat if x then break end f() until y",
        "repeat repeat f() until x until y",
        "repeat f() until false",
        "repeat f() until f()",
        "repeat local x=f() until x",
        "while not (x<y) do f() end",
        "repeat f() until not (x<=y)",
        "while x do local y=f() g=function() return y end if z then break end end",
        "repeat local x=f() g=function() return x end until x",
        "while true do end",
        "while x do end",
        "repeat until x",
        "repeat until false",
        "while x do while y do if z then break end f() end end",
        "while x and y do f() end",
        "while f() and g() do h() end",
        "while x<10 and y~=0 do x=x+1 end",
        "repeat f() until x and y",
        "repeat f() until g() and h()",
        "repeat x=x+1 until x>1 and y~=0",
        "return a and b",
    ] {
        roundtrip(source);
    }
}

#[test]
fn malformed_numeric_loop_links_fail_without_panicking() {
    let mut target = codegen::compile(b"for i=1,10 do f(i) end", "test.lua").unwrap();
    let closing = target
        .main
        .code
        .iter_mut()
        .find(|word| **word >> 25 == 63)
        .unwrap();
    // Still a valid register span, but no longer paired with FORPREP's base.
    *closing = (*closing & !255) | 1;
    let error = decompiler::decompile(&target, "test.lua").unwrap_err();
    assert!(error.to_string().contains("matching FORLOOP"), "{error}");
}

#[test]
fn iterator_loops_recompile_exactly() {
    for source in [
        "for k,v in pairs(t) do f(k,v) end",
        "for v in iter() do f(v) end",
        "for k,v in next,t,nil do f(k,v) end",
        "for k,v in pairs(t) do if k==x then break end f(v) end",
        "for k,v in pairs(t) do for i=1,v do f(k,i) end end",
        "local x=0 for k,v in pairs(t) do x=x+v end return x",
        "for k,v in pairs(t) do f=function() return k,v end end",
        "for a,b,c in iter() do end",
        "for k,v in pairs(t) do for a,b in pairs(v) do f(k,a,b) end end",
        "for k,v in pairs(t) do f=function() return k end if x then break end end",
        "for k,v in f,g,h() do f(k,v) end",
    ] {
        roundtrip(source);
    }
}

#[test]
fn numeric_loops_recompile_exactly() {
    for source in [
        "for i=1,10 do f(i) end",
        "for i=10,1,-1 do f(i) end",
        "for i=a(),b(),c() do f(i) end",
        "local x=0 for i=1,10 do x=x+i end return x",
        "for i=1,10 do for j=1,i do f(i,j) end end",
        "for i=1,10 do if i==5 then break end f(i) end",
        "for i=1,10 do if x then f() else g() end end",
        "for i=1,10 do local x=i+1 f(x) end",
        "for i=1,10 do end",
        "for i=1,10 do break end",
        "for i=1,10 do f=function() return i end end",
        "for i=1,10 do f=function() return i end if x then break end end",
        "for i=1,10 do local x=i f=function() return x end end",
    ] {
        roundtrip(source);
    }
}

#[test]
fn forward_conditionals_recompile_exactly() {
    for source in [
        "if x then f() end",
        "if not x then f() end",
        "if x then f() else g() end",
        "if x then f() elseif y then g() else h() end",
        "if x == 1 then f() end",
        "if x ~= 1 then f() end",
        "if x < 1 then f() end",
        "if x <= 1 then f() end",
        "if x > 1 then f() end",
        "if x >= 1 then f() end",
        "if x then if y then f() end end",
        "return function(x) if x then return 1 else return 2 end end",
        "local x=1 if y then x=2 else x=3 end return x",
        "if x then local y=f() g(y) end h()",
        "if x then f() else end",
        "if x then end",
        "local x=f() if x then g(x) end return x",
        "local x=f() if x then g() end h()",
        "if f() > g() then h() end",
        "if x then local y=1 f=function() return y end end",
        "if x and y then f() end",
        "if x == 1 and y ~= 2 then f() end",
    ] {
        let target = codegen::compile(source.as_bytes(), "test.lua").unwrap();
        let recovered =
            decompiler::decompile(&target, "test.lua").unwrap_or_else(|e| panic!("{source}: {e}"));
        let rebuilt = codegen::compile(recovered.as_bytes(), "test.lua").unwrap();
        assert_eq!(
            bytecode::write(&target).unwrap(),
            bytecode::write(&rebuilt).unwrap()
        );
    }
}

#[test]
fn parenthesized_call_statement_boundaries_recompile_exactly() {
    for source in [
        "a(nil,nil,1); (nil)(nil,nil,nil,(b-a)/(1-b)); a=nil..nil..a..b",
        "local a={} a={} call(1,{},2,{}); ({} )(); a={}+1 local b=x..{}..y",
        "local a={1,2,3}; ({1,2,...,3})(a,{...},nil,{nil,nil,nil}); g[{}]={{{{}}}}",
    ] {
        roundtrip(source);
    }
}

#[test]
fn short_circuit_assignments_to_existing_locals_recompile_exactly() {
    for source in [
        "local a=a and b local b=c or d a=c and d a=b or c",
        "local a,b,c,d a=b and c or d a=b or c and d a=a or b or c a=a and b and c",
    ] {
        roundtrip(source);
    }
}

#[test]
fn uncaptured_scopes_and_single_local_aliases_recompile_exactly() {
    for source in [
        "do local x=12 print(x) end x=12 print(x)",
        "local x=1 local y=x return y",
        "do local x=1 f(x) end do local x=2 g(x) end h()",
    ] {
        roundtrip(source);
    }
}

#[test]
fn assignment_result_lists_preserve_padding_and_excess_values() {
    for source in [
        "a,b=b,a",
        "a,b,c=1,2,3 local a,b,c=12,34,56 a,b,c=1 a,b,c=1,2,3 a,b,c=nil a,b,c=1,2,3,4",
        "local a,b,c=12,34,56 a,b,c=1,2,3 a,b,c=nil a,b,c=... a,b,c=nil,nil,nil,nil a,b,c=1,2,3,4,5,6,7",
    ] {
        roundtrip(source);
    }
}

#[test]
fn comparison_operands_survive_overwriting_assignments() {
    roundtrip("local a=a==b local b=c~=c a=a<b c=c<=d e=f>=g h=i>j h=a>b a=a+(b==c)");
}

#[test]
fn constructors_inside_short_circuit_values_recompile_exactly() {
    for source in [
        "local z=z or {z or b}",
        "local a=a and {a and b,c}",
        "local z=z or {field=z or b,[f()]=g() and h()}",
    ] {
        roundtrip(source);
    }
}

#[test]
fn conditions_preserve_constant_interning_order_and_local_tests() {
    for source in [
        "local a if a+1>=0 then return end if 2<=a+3 then return end if a>4 then return end if 5<a then return end if b+1>0 then return end",
        "local x repeat local f=function() return x end local y=1 until y",
    ] {
        roundtrip(source);
    }
}

#[test]
fn tail_branches_can_share_a_while_backedge() {
    roundtrip(
        "while a do local a=12 if a then local b=34 if b then a() end else local c=56 end end",
    );
}

#[test]
fn nested_loop_breaks_threaded_to_outer_while_headers() {
    for source in [
        "while a do local a=12 while b do local b=34 do break end end end",
        "while true do local a=12 for i=0,5 do local b=34 do break end end end",
    ] {
        roundtrip(source);
    }
}

#[test]
fn threaded_constant_false_blocks_keep_separate_capture_scopes() {
    roundtrip(
        "if false then local a=1 end if false then local a=12 local function b() a=a+1 end return a end while a do return a end",
    );
}

#[test]
fn mixed_assignment_addresses_and_multret_prefixes_keep_order() {
    for source in [
        "local a,b,c=12,34,56 b,c,a=d(a,b,c),d(a,b,c) a,g,f[1]=5,nil,true a,f.f,g[a]=f,g,3,nil a=12 b=34 c=56",
        "local a=1 a=f()+1,a and b local t=a and {a and b,c}",
        "local a=1 a=a+1,a and b local t=a and {a and b,c}",
        "local t={} if t:getCount()>0 then f() end if 2<=a+3 then return end if t:getCount()>0 then g() end",
    ] {
        roundtrip(source);
    }
}

#[test]
fn repeat_condition_producers_keep_nested_scopes_and_assignments() {
    for source in [
        "local a repeat local b=12 until a and b",
        "local a repeat repeat local b=12 until a until b",
        "local a repeat repeat a=34 until a local b=b until b",
        "local a repeat repeat a=34 until a a=43 until b",
        "local a local a1=5 repeat repeat a=34 until a a=a1 until b",
    ] {
        roundtrip(source);
    }
}

#[test]
fn discarded_local_initializers_do_not_occupy_the_next_local_slot() {
    for source in [
        "local x=1 local a=(x~=y and z)+1,x and b local a=a and {a and b,c}",
        "local a=1 local a=f()+1,a and b local a=a and {a and b,c}",
    ] {
        roundtrip(source);
    }
}
