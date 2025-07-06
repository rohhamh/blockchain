## Roadmap
1. Choosing validators
> 1. must be randomly chosen and should be unique, the previous row must seed the random function
> ~2. use a vector for witness signatures~
> 3. the account chain passed to Transaction::verify must be up to the time transaction was made
2. add account only after first transaction
> ~hold a self-transactions pool in memory, find witnesses and send signing request to each of them
> on response check the pool to find the target trx, and add the signature to it
> when verification passes for a trx, publish it~
> if self not in account_chain we should publish self,
> or on the receiving nodes, if the sender had never been seen before,
> they should sign the account info too and return it
3. ~Multi Transaction~ and incoming trx sorting
4. Test and verify NAT traversal
5. Gas fee and validator compensation
> for each transaction some coins must be transferred to account 0x0 from the sender
> and from account 0x0's "dollar" currency must be transferred to the validators
6. Consensus of trxs
7. Fix TODO and FIXME comments
8. Add actual verification of data
9. Persist data
10. VM
11. Swap pool support
