//! Shared T6/T7/T8 source-recovery regressions, including previously supported shapes.
use hvk_tool::bytecode::Target;
#[path = "common/recovery.rs"]
mod recovery;

#[test]
fn evaluated_operands_stay_before_short_circuit_branches() {
    for target in [
        Target::Pc,
        Target::T7Pc,
        Target::T7Ps4,
        Target::T7Ps4Hash2,
        Target::T8Ps4,
    ] {
        for source in [
            "return function(x,y,z) local result=false local a=f(x) local b=g(y) result=a and a~=z and b return result end",
            "return function(x,y) local a=f(x) local b=g(y) local result=not h(x) and (k(a) or m(b)) return result end",
        ] {
            recovery::assert_exact(source, "test.lua", target);
        }
    }
}

#[test]
fn materialized_comparisons_remain_condition_operands() {
    for target in [
        Target::Pc,
        Target::T7Pc,
        Target::T7Ps4,
        Target::T7Ps4Hash2,
        Target::T8Ps4,
    ] {
        for source in [
            "return function(a,b,m,x,y) if a==(m==x) or b==(m==y) then f() end end",
            "local a,b=... return function(o,m) if a==(o.id==m.x) or b==(o.id==m.y) then f() end end",
        ] {
            recovery::assert_exact(source, "test.lua", target);
        }
    }
}

#[test]
fn branch_scopes_and_materialized_values_preserve_registers() {
    for target in [
        Target::Pc,
        Target::T7Pc,
        Target::T7Ps4,
        Target::T7Ps4Hash2,
        Target::T8Ps4,
    ] {
        for source in [
            "return function(a,b,c) local base=get(); local disabled=not (check('br') or check('svz')); return base+(disabled and 0 or c) end",
            "return function(a,b) local n=b; n=n*100; return math.floor(n) end",
            "return function(o) local m=get(); local ready=m.a and m.a:get(); if ready then o.disabled=nil else o.disabled=true end end",
            "return function(flag) if flag then f() else local bundle=get(); g(bundle.field) end local unlocked=true or check(); if unlocked then h() end end",
            "return function(a,b,c) local ready=check() or a or fallback(); if ready then f(b,c) end end",
            "return function(a,b,k) local result; local x=get(); local y=a and a[k] or nil; local z=b and b[k] or nil; result=y and y.field and y.field:get() or nil; if z then use(z,result,x) end end",
            "return function(flag,x,other) local result if flag or true then local items=get(); for _,v in ipairs(items) do if v==x then result=v break end end elseif other then result=f() else result=g() end return result end",
            "return function(a,b,c) if a then f() elseif b then g() elseif c then h() else j() end local flag=false; return flag end",
            "return function(a,b) if false then if a then f() elseif b then g() end end end",
        ] {
            recovery::assert_exact(source, "test.lua", target);
        }
    }
}

#[test]
fn short_circuit_values_end_at_payload_owners() {
    for target in [
        Target::Pc,
        Target::T7Pc,
        Target::T7Ps4,
        Target::T7Ps4Hash2,
        Target::T8Ps4,
    ] {
        for source in [
            "return function(o) local x=o:get() local y=x and x.field f(y,false) end",
            "return function(o,k) local x=o:get(k) return x or o.field end",
            "return function(x) return x or Global.a.b end",
            "return function(x,k) return x and Global[k] end",
            "return function(x) local y=3 return x or function() return y end end",
            "return function(f,a,b) local x=f(nil,b) return x~=0 and x or a end",
            "return function(x) return (A.flag or A.flag2) and x or '$white' end",
        ] {
            recovery::assert_exact(source, "test.lua", target);
        }
    }
}

#[test]
fn method_key_spills_do_not_declare_self_temporaries() {
    let calls: String = (0..140)
        .map(|i| format!("o:method{i}('value{i}');"))
        .collect();
    let source = format!("return function(o) {calls} end");
    for target in [
        Target::Pc,
        Target::T7Pc,
        Target::T7Ps4,
        Target::T7Ps4Hash2,
        Target::T8Ps4,
    ] {
        recovery::assert_exact(&source, "test.lua", target);
    }
}

#[test]
fn conditional_calls_can_build_table_arguments() {
    for target in [
        Target::Pc,
        Target::T7Pc,
        Target::T7Ps4,
        Target::T7Ps4Hash2,
        Target::T8Ps4,
    ] {
        for source in [
            "return function(o,k,x) if not o.callbacks[k] or not o.callbacks[k](o,o,{controller=x}) then o:remove(k,o) end end",
            "return function(o,k,x) if not o.callbacks[k] or not o.callbacks[k](o,{{x},field=x}) then o:remove(k) end end",
            "return function(a,b,c) local v=f(a,b,c) if v=='medium' then local enabled=g('x')=='1' if not enabled then v='none' end end return v end",
            "local m=f() local v=g(m) if v==0 then v=1 else v=0 end h(m,v)",
            "return function(x,event) if x then local v=f(x) if event and v==event then return 1 end end end",
            "return function(o,k,event) for i=1,3 do local name='slot'..i local m=o:get(k,name..'.item') if m then local v=E.get(m) if event and v==event then return name end end end end",
        ] {
            recovery::assert_exact(source, "test.lua", target);
        }
    }
}

#[test]
fn loop_break_conditions_keep_reused_locals() {
    for source in [
        "return function(n) for i=1,n do local v=f(i) if not v or v<Limit then break end g(v) end end",
        "return function(n) for i=1,n do local v=f(i) if not v then break end if v<Limit then break end g(v) end end",
    ] {
        for target in [
            Target::Pc,
            Target::T7Pc,
            Target::T7Ps4,
            Target::T7Ps4Hash2,
            Target::T8Ps4,
        ] {
            recovery::assert_exact(source, "test.lua", target);
        }
    }
}

#[test]
fn nested_boolean_results_keep_their_materialization_boundary() {
    for source in [
        "return function() return outer() and not (not a() or not b() or c()) end",
        "return function() return outer() and (a() and b() and not c()) end",
        "return function() return outer() or (a() and b() and not c()) end",
        "return function() return outer() and (a() and not b()) end",
    ] {
        for target in [
            Target::Pc,
            Target::T7Pc,
            Target::T7Ps4,
            Target::T7Ps4Hash2,
            Target::T8Ps4,
        ] {
            recovery::assert_exact(source, "test.lua", target);
        }
    }
}

#[test]
fn discarded_short_circuit_initializers_do_not_declare_scratch_locals() {
    let source = "return function(o) local x=0, not P.enabled and get(o:read()) o.list:find({value=x},nil,false,nil) end";
    for target in [
        Target::Pc,
        Target::T7Pc,
        Target::T7Ps4,
        Target::T7Ps4Hash2,
        Target::T8Ps4,
    ] {
        recovery::assert_exact(source, "test.lua", target);
    }
}

#[test]
fn recovered_local_lifetimes_and_condition_boundaries_are_exact() {
    for source in [
        "return function(o,x) local id=o.id if f(x)==id then return id end end",
        "return function() local t=f() value=g()+t end",
        "return function(a,b,x,y,z,w) local t={x,y,z,w} local old=t[a] t[a]=t[b] t[b]=old return unpack(t) end",
        "return function() do local a=f() local b=g() local c=h() if a then f(b,c) end end local t={} for k,v in pairs(xs) do t[k]=v end return t end",
        "return function(x,y,z) local a=f() if x then local b=g() local c=h(b) local d=k() if c<d then l(x,m(c)) return end end for i=1,10 do p(i) end end",
        "return function(x,k,z) if f() and (x~=k or g()==z) then else h() end end",
        "return function(xs,limit,cutoff) local index=1 for k,v in pairs(xs) do if limit<k or v.p>cutoff then break else index=k end end return index end",
        "return function(x,y,b) local a=x==y a=b and a return a end",
        "return function(x) local a=true if f() then a=not E.flag and g(x or E.x) end return a end",
        "return function(x,y,z,w,q,k,v) local b=(x==y and q) or (z==w and q) if b then b=k~=v end return b end",
        "return function(x,y,z) local b=f()>1 or D.flag()==true if b and x<=y or y<=x and z<=y then return x end return 0 end",
        "return function(o) local flag=G.methods.check() o.value=flag and (o.value or false) end",
        "return function() if f() or 0<(g() or 0) then h() else k() end end",
        "return function() return a() and b() and not (c() or not d()) end",
        "repeat break until true repeat break until true repeat break until true",
    ] {
        for target in [
            Target::Pc,
            Target::T7Pc,
            Target::T7Ps4,
            Target::T7Ps4Hash2,
            Target::T8Ps4,
        ] {
            recovery::assert_exact(source, "test.lua", target);
        }
    }
}
#[test]
fn formerly_supported_boolean_and_constructor_assignments_are_exact() {
    for source in [
        "return function(k) return (nil and (k <= 1)) or h end",
        "return function(k,x) return (x and nil and (k <= 1)) or h end",
        "return function(k,x) return (nil and x and (k <= 1)) or h end",
        "return function(a,b) a = {x=1} or out E.g() end",
        "return function(a,b) a = {x=1} and out E.g() end",
        "return function(a,b) a = {1,2} or out E.g() end",
        "return function(a,b) a = {1,2} and out E.g() end",
        "return function(a,b) local t={x=1} a=t or out E.g() end",
        "return function(a,b) local t={1,2} a=t and out E.g() end",
        "return function(a,b) a = a or {x=1} E.g() end",
        "return function(a,b) local t={x=1} if b then E.g(t) end end",
    ] {
        for target in [
            Target::Pc,
            Target::T7Pc,
            Target::T7Ps4,
            Target::T7Ps4Hash2,
            Target::T8Ps4,
        ] {
            recovery::assert_exact(source, "test.lua", target);
        }
    }
}
