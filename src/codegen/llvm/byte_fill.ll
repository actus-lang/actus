; Each of the %size bytes at %target is %byte. Words are written where the place is aligned for
; them, and single bytes otherwise.
; NAME is the symbol, WORD the integer of an address, BYTES its size, REST one byte less and ONES
; a word of which every byte is one.

GROUP
define weak ptr @NAME(ptr %target, i32 %byte, WORD %size) #0 MEMBER {
entry:
  %single = trunc i32 %byte to i8
  %low = zext i8 %single to WORD
  %word = mul WORD %low, ONES
  %to = ptrtoint ptr %target to WORD
  %offset = and WORD %to, REST
  %aligned = icmp eq WORD %offset, 0
  %whole = and WORD %size, -BYTES
  %words = select i1 %aligned, WORD %whole, WORD 0
  br label %up

up:
  %up.at = phi WORD [ 0, %entry ], [ %up.next, %up.word ]
  %up.more = icmp ult WORD %up.at, %words
  br i1 %up.more, label %up.word, label %end

up.word:
  %up.target = getelementptr i8, ptr %target, WORD %up.at
  store WORD %word, ptr %up.target, align BYTES
  %up.next = add WORD %up.at, BYTES
  br label %up

end:
  %end.at = phi WORD [ %up.at, %up ], [ %end.next, %end.byte ]
  %end.more = icmp ult WORD %end.at, %size
  br i1 %end.more, label %end.byte, label %done

end.byte:
  %end.target = getelementptr i8, ptr %target, WORD %end.at
  store i8 %single, ptr %end.target, align 1
  %end.next = add WORD %end.at, 1
  br label %end

done:
  ret ptr %target
}

attributes #0 = { nounwind "no-builtins" }
